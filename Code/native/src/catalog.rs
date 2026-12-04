//! @brief 기존 SQLite PCB 카탈로그에서 출처와 제품을 읽고 원문 JSON을 보존한다.

use crate::canonical::sha256;
use crate::{Error, Result, canonical_bytes};
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params_from_iter};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SCHEMA: &str = "rfad.catalog/0.1";
const IMPORT: &str = "rfad.catalog.import/1";
const MAX_RESPONSE: usize = 48 * 1024;
const MAX_PAGE: usize = 100;
const MAX_RAW: usize = 8192;
const ENTITIES: [&str; 2] = ["products", "sources"];

/// @brief 구성된 카탈로그 파일을 조회하며 실제 질의마다 읽기 전용 트랜잭션을 연다.
pub struct Catalog
{
    path: Option<PathBuf>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Entity
{
    Products,
    Sources,
}

impl Entity
{
    fn table(self) -> &'static str
    {
        match self
        {
            Self::Products => "products",
            Self::Sources => "sources",
        }
    }

    fn id(self) -> &'static str
    {
        match self
        {
            Self::Products => "product_id",
            Self::Sources => "source_id",
        }
    }

    fn fields(self) -> [&'static str; 4]
    {
        match self
        {
            Self::Products => ["publisher", "product", "dataset_role", "laminate_manufacturer"],
            Self::Sources => ["publisher", "title", "url", "local_path"],
        }
    }

    fn search_fields(self) -> [&'static str; 3]
    {
        match self
        {
            Self::Products => ["publisher", "product", "laminate_manufacturer"],
            Self::Sources => ["publisher", "title", "url"],
        }
    }

    fn selection(self) -> String
    {
        let id = self.id();
        let text = self.fields().map(|name| format!("substr({name},1,513) AS {name}")).join(",");
        let availability = if matches!(self, Self::Sources) { ",local_available" } else { "" };
        format!("substr({id},1,1025) AS {id},{text},substr(raw_sha256,1,65) AS raw_sha256{availability}")
    }

    fn summary(self, row: &Row) -> Result<Value>
    {
        let id: String = row.get(self.id())?;
        check_text(&id, 1024, false)?;
        let digest: String = row.get("raw_sha256")?;
        if !valid_digest(&digest)
        {
            return Err(Error::Integrity("카탈로그 원문 해시 형식이 다릅니다."));
        }
        let mut item = json!({"id":id,(self.id()):id,"review_flags":[],"raw_sha256":digest});
        let mut truncated = Vec::new();
        for name in self.fields()
        {
            let text: Option<String> = row.get(name)?;
            item[name] = text.map(|text| {
                if text.chars().count() > 512
                {
                    truncated.push(name);
                }
                text.chars().take(512).collect::<String>()
            }).into();
        }
        if matches!(self, Self::Sources)
        {
            let available: i64 = row.get("local_available")?;
            if !matches!(available, 0 | 1)
            {
                return Err(Error::Schema("카탈로그 출처 가용성은 불리언이어야 합니다."));
            }
            item["local_available"] = json!(available == 1);
        }
        item["truncated_fields"] = json!(truncated);
        Ok(item)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search
{
    entity: Entity,
    #[serde(default)]
    filters: Map<String, Value>,
    #[serde(default)]
    query: String,
    limit: Option<usize>,
    #[serde(default)]
    offset: usize,
    catalog_id: Option<String>,
    #[serde(default)]
    include_total: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Detail
{
    entity: Entity,
    id: String,
    #[serde(default)]
    raw_offset: usize,
    raw_limit: Option<usize>,
    catalog_id: Option<String>,
}

impl Catalog
{
    /// @brief 선택적 경로는 실행 설정에서만 받고 원문 자료 디렉터리를 탐색하지 않는다.
    pub fn new(path: Option<&Path>) -> Self
    {
        Self { path: path.map(Path::to_owned) }
    }

    /// @brief 연결 상태와 사용 가능한 개체, 원본 해시 및 개정 ID를 반환한다.
    pub fn status(&self) -> Value
    {
        let mut view = json!({"schema":SCHEMA,"configured":self.path.is_some(),"available":false,
            "state":"unconfigured","readiness":"not_assessed"});
        match self.connection()
        {
            Ok((_, metadata)) =>
            {
                view["available"] = json!(true);
                view["state"] = json!("ready");
                for key in ["catalog_id", "import_version", "created_at", "source_index_sha256", "source_canonical_sha256"]
                {
                    if let Some(value) = metadata.get(key).and_then(Value::as_str).filter(|value| value.chars().count() <= 256)
                    {
                        view[key] = json!(value);
                    }
                }
                view["limits"] = json!({"page_size":MAX_PAGE,"result_bytes":MAX_RESPONSE,"raw_characters":MAX_RAW});
                view["entities"] = json!(ENTITIES);
                view["counts"] = json!({"products":metadata["counts"]["products"],"sources":metadata["counts"]["sources"]});
            }
            Err(error) =>
            {
                let state = match &self.path
                {
                    None => "unconfigured",
                    Some(path) if !path.is_file() => "missing",
                    _ => "invalid",
                };
                let message = error.to_string();
                let (code, diagnostic) = message.split_once(' ').unwrap_or(("E_SCHEMA", &message));
                view["state"] = json!(state);
                view["diagnostic"] = json!({"code":code,"message":diagnostic,"details":{"state":state}});
            }
        }
        view
    }

    /// @brief 승인된 필터와 문자 리터럴로 검색하고 같은 개정 안에서만 페이지를 진행한다.
    pub fn search(&self, input: Value) -> Result<Value>
    {
        let request: Search = serde_json::from_value(input)?;
        let limit = request.limit.unwrap_or(25);
        if !(1..=MAX_PAGE).contains(&limit) || request.offset > 1_000_000
        {
            return Err(Error::Schema("카탈로그 페이지의 범위를 벗어났습니다."));
        }
        check_text(&request.query, 256, true)?;
        let (database, metadata) = self.connection()?;
        revision(&metadata, request.catalog_id.as_deref(), request.offset)?;
        let mut conditions = Vec::new();
        let mut arguments = Vec::new();
        for (field, value) in &request.filters
        {
            let text_filter = match request.entity
            {
                Entity::Products => request.entity.fields().contains(&field.as_str()),
                Entity::Sources => field == "publisher",
            };
            let bound = if text_filter
            {
                let text = value.as_str().ok_or(Error::Schema("카탈로그 검색 문자열이 필요합니다."))?;
                check_text(text, 512, false)?;
                SqlValue::Text(text.to_owned())
            }
            else if matches!(request.entity, Entity::Sources) && field == "local_available"
            {
                SqlValue::Integer(i64::from(value.as_bool().ok_or(Error::Schema("출처 가용성에는 불리언이 필요합니다."))?))
            }
            else
            {
                return Err(Error::Schema("이 카탈로그 개체에서 지원하지 않는 필터입니다."));
            };
            conditions.push(format!("{field}=?"));
            arguments.push(bound);
        }
        if !request.query.is_empty()
        {
            let like = format!("%{}%", request.query.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
            let terms = request.entity.search_fields().map(|name| format!("{name} LIKE ? ESCAPE '\\'"));
            conditions.push(format!("({})", terms.join(" OR ")));
            arguments.extend(std::iter::repeat_n(SqlValue::Text(like), terms.len()));
        }
        let table = request.entity.table();
        let clause = if conditions.is_empty() { String::new() } else { format!(" WHERE {}", conditions.join(" AND ")) };
        let mut response = json!({"catalog_id":metadata["catalog_id"],"entity":table,"readiness":"not_assessed",
            "offset":request.offset,"limit":limit,"items":[],"returned_count":0,"has_more":false,
            "next_offset":null,"limited_by_bytes":false});
        if request.include_total
        {
            let total: i64 = database.query_row(&format!("SELECT count(*) FROM {table}{clause}"),
                params_from_iter(&arguments), |row| row.get(0))?;
            response["total_count"] = json!(total);
        }
        arguments.push(SqlValue::Integer((limit + 1) as i64));
        arguments.push(SqlValue::Integer(request.offset as i64));
        let mut statement = database.prepare(&format!("SELECT {} FROM {table}{clause} ORDER BY {} LIMIT ? OFFSET ?",
            request.entity.selection(), request.entity.id()))?;
        let mut rows = statement.query(params_from_iter(&arguments))?;
        let mut bytes = canonical_bytes(&response)?.len();
        let mut items = Vec::new();
        while let Some(row) = rows.next()?
        {
            response["has_more"] = json!(true);
            if items.len() == limit
            {
                break;
            }
            let item = request.entity.summary(row)?;
            bytes += canonical_bytes(&item)?.len() + 1;
            if bytes > MAX_RESPONSE - 256
            {
                response["limited_by_bytes"] = json!(true);
                break;
            }
            items.push(item);
            response["has_more"] = json!(false);
        }
        if response["has_more"] == true
        {
            response["next_offset"] = json!(request.offset + items.len());
        }
        response["returned_count"] = json!(items.len());
        response["items"] = json!(items);
        Ok(response)
    }

    /// @brief 원문을 정규화하지 않고 유니코드 문자 구간과 전체 원문의 해시를 반환한다.
    pub fn get(&self, input: Value) -> Result<Value>
    {
        let request: Detail = serde_json::from_value(input)?;
        let limit = request.raw_limit.unwrap_or(4096);
        if !(1..=MAX_RAW).contains(&limit) || request.raw_offset > i32::MAX as usize
        {
            return Err(Error::Schema("카탈로그 원문 페이지의 범위를 벗어났습니다."));
        }
        check_text(&request.id, 1024, false)?;
        let (database, metadata) = self.connection()?;
        revision(&metadata, request.catalog_id.as_deref(), request.raw_offset)?;
        let entity = request.entity;
        let table = entity.table();
        let mut statement = database.prepare(&format!(
            "SELECT {},length(raw_json),substr(raw_json,?,?) FROM {table} WHERE {}=?", entity.selection(), entity.id()
        ))?;
        let mut rows = statement.query(rusqlite::params![(request.raw_offset + 1) as i64, limit as i64, request.id])?;
        let row = rows.next()?.ok_or(Error::Resource("요청한 카탈로그 항목이 없습니다."))?;
        let index = row.as_ref().column_count() - 2;
        let total: usize = row.get(index)?;
        let text: String = row.get(index + 1)?;
        if request.raw_offset > total
        {
            return Err(Error::Schema("요청한 오프셋이 카탈로그 원문의 문자 수를 넘었습니다."));
        }
        let item = entity.summary(row)?;
        let end = request.raw_offset + text.chars().count();
        let complete = end == total;
        if request.raw_offset == 0 && complete && item["raw_sha256"].as_str() != Some(&sha256(text.as_bytes()))
        {
            return Err(Error::Integrity("카탈로그 원문과 저장된 해시가 일치하지 않습니다."));
        }
        let response = json!({"catalog_id":metadata["catalog_id"],"entity":table,"readiness":"not_assessed",
            "raw":{"format":"json","encoding":"utf-8","offset_unit":"unicode_codepoints","offset":request.raw_offset,
                "text":text,"total_characters":total,"sha256":item["raw_sha256"],
                "next_offset":(!complete).then_some(end),"complete":complete},"item":item});
        if canonical_bytes(&response)?.len() > MAX_RESPONSE
        {
            return Err(Error::Resource("카탈로그 상세 응답 크기가 상한을 넘었습니다."));
        }
        Ok(response)
    }

    fn connection(&self) -> Result<(Connection, Value)>
    {
        let path = self.path.as_ref().ok_or(Error::Resource("카탈로그 인덱스가 설정되지 않았습니다."))?;
        if !path.is_file()
        {
            return Err(Error::Resource("카탈로그 인덱스 파일이 없습니다."));
        }
        let database = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        database.busy_timeout(Duration::from_secs(1))?;
        let mut slices = 0;
        database.progress_handler(1000, Some(move || {
            slices += 1;
            slices > 20_000
        }));
        database.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; BEGIN")?;
        let version: i64 = database.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version != 1
        {
            return Err(Error::Version("지원하지 않는 카탈로그 SQLite 버전입니다."));
        }
        for table in ["meta", "products", "sources"]
        {
            let declared = database.query_row(
                "SELECT sql FROM sqlite_schema WHERE name=? AND type='table'", [table], |row| row.get::<_, String>(0)
            ).optional()?;
            if !declared.as_deref().is_some_and(|sql| sql.starts_with("CREATE TABLE "))
            {
                return Err(Error::Schema("카탈로그 일반 테이블이 없습니다."));
            }
        }
        for entity in [Entity::Products, Entity::Sources]
        {
            database.prepare(&format!("SELECT {},raw_json FROM {} LIMIT 0", entity.selection(), entity.table()))?;
        }
        let mut values = Map::new();
        {
            let mut statement = database.prepare("SELECT key,substr(value,1,16385) FROM meta WHERE key IN (
                'schema','import_version','catalog_id','source_index_sha256','source_canonical_sha256','created_at','counts')")?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()?
            {
                let key: String = row.get(0)?;
                let value: String = row.get(1)?;
                if value.chars().count() > 16384
                {
                    return Err(Error::Schema("카탈로그 메타데이터가 허용 크기를 초과했습니다."));
                }
                values.insert(key, serde_json::from_str(&value)?);
            }
        }
        let metadata = Value::Object(values);
        if metadata["schema"] != SCHEMA || metadata["import_version"] != IMPORT
        {
            return Err(Error::Version("지원하지 않는 카탈로그 스키마 또는 변환 버전입니다."));
        }
        check_text(metadata["catalog_id"].as_str().ok_or(Error::Schema("카탈로그 개정 ID가 필요합니다."))?, 256, false)?;
        if ENTITIES.iter().any(|entity| !metadata["counts"][entity].is_u64())
        {
            return Err(Error::Schema("카탈로그 개체별 건수가 필요합니다."));
        }
        Ok((database, metadata))
    }
}

fn revision(metadata: &Value, expected: Option<&str>, offset: usize) -> Result<()>
{
    if let Some(expected) = expected
    {
        check_text(expected, 256, false)?;
        if metadata["catalog_id"] != expected
        {
            return Err(Error::Conflict("카탈로그 개정이 변경되었습니다. 첫 페이지부터 다시 조회하십시오."));
        }
    }
    else if offset > 0
    {
        return Err(Error::Schema("후속 페이지에는 최초 응답의 카탈로그 개정 ID가 필요합니다."));
    }
    Ok(())
}

fn check_text(value: &str, max: usize, empty: bool) -> Result<()>
{
    if (!empty && value.is_empty()) || value.chars().count() > max || value.contains('\0')
    {
        return Err(Error::Schema("카탈로그 문자열 길이 또는 문자가 유효하지 않습니다."));
    }
    Ok(())
}

fn valid_digest(value: &str) -> bool
{
    value.len() == 64 && value.bytes().all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}

impl From<rusqlite::Error> for Error
{
    fn from(error: rusqlite::Error) -> Self
    {
        let code = error.sqlite_error_code();
        if matches!(code, Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked |
            rusqlite::ErrorCode::OperationInterrupted))
        {
            return Self::Resource("카탈로그 읽기 시간 또는 실행 상한에 도달했습니다.");
        }
        Self::Schema("카탈로그 SQLite 인덱스의 열 또는 값 형식이 올바르지 않습니다.")
    }
}
