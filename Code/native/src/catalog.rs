//! @brief 기존 SQLite PCB 카탈로그의 개체를 읽고 원문 JSON을 보존한다.

use crate::canonical::sha256;
use crate::{Error, Result, canonical_bytes};
use rusqlite::types::{Value as SqlValue, ValueRef};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params_from_iter};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

mod build;
mod observed_properties;
pub(crate) use observed_properties::{adoption_reasons, missing_condition, property_conditions};
mod selection;
mod stackup;
mod stackup_match;
mod stackup_suggestions;
pub use build::build_pcb_catalog;
mod template_rows;
mod template_stackup;
pub(crate) use selection::SelectionReader;
pub(crate) use stackup::stackup_source;

const SCHEMA: &str = "rfad.catalog/0.1";
const IMPORT: &str = "rfad.catalog.import/1";
const MAX_RESPONSE: usize = 48 * 1024;
const MAX_PAGE: usize = 100;
const MAX_RAW: usize = 8192;
const ENTITIES: [Entity; 7] = [
    Entity::Observations, Entity::Products, Entity::Stackups, Entity::Sources,
    Entity::NativeTemplates, Entity::NativeComponents, Entity::NativeEvidence,
];

/// @brief 구성된 카탈로그 파일을 조회하며 실제 질의마다 읽기 전용 트랜잭션을 연다.
#[derive(Clone)]
pub struct Catalog
{
    path: Option<PathBuf>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Entity
{
    Observations,
    Products,
    Stackups,
    Sources,
    NativeTemplates,
    NativeComponents,
    NativeEvidence,
}

impl Entity
{
    fn table(self) -> &'static str
    {
        match self
        {
            Self::Observations => "observations",
            Self::Products => "products",
            Self::Stackups => "stackups",
            Self::Sources => "sources",
            Self::NativeTemplates => "native_templates",
            Self::NativeComponents => "native_components",
            Self::NativeEvidence => "native_evidence",
        }
    }

    fn id(self) -> &'static str
    {
        match self
        {
            Self::Observations => "record_id",
            Self::Products => "product_id",
            Self::Stackups => "stackup_id",
            Self::Sources => "source_id",
            Self::NativeTemplates => "template_id",
            Self::NativeComponents => "component_id",
            Self::NativeEvidence => "evidence_id",
        }
    }

    fn fields(self) -> &'static [&'static str]
    {
        match self
        {
            Self::Observations => &["product_id", "stackup_id", "source_id", "publisher", "product", "dataset_role",
                "material_form", "value_type", "source_file"],
            Self::Products => &["publisher", "product", "dataset_role", "laminate_manufacturer"],
            Self::Stackups => &["publisher", "source_stackup_id", "label"],
            Self::Sources => &["publisher", "title", "url", "local_path"],
            Self::NativeTemplates => &["stackup_id", "publisher", "template_key", "kind", "source_id", "source_path",
                "source_pointer", "source_sha256", "stackup_label"],
            Self::NativeComponents => &["template_id", "stackup_id", "publisher", "source_id", "source_path",
                "source_pointer", "source_sha256", "kind"],
            Self::NativeEvidence => &["kind", "source_path", "source_pointer", "source_sha256"],
        }
    }

    fn numbers(self) -> &'static [&'static str]
    {
        match self
        {
            Self::Observations => &["frequency_ghz", "frequency_min_ghz", "frequency_max_ghz", "df_frequency_ghz",
                "dk", "dk_min", "dk_max", "df", "df_min", "df_max", "thickness_mm"],
            Self::Stackups => &["layer_count", "nominal_thickness_mm", "native_available"],
            Self::Sources => &["local_available"],
            Self::NativeTemplates => &["layer_count", "nominal_thickness_mm"],
            Self::NativeComponents => &["component_order"],
            _ => &[],
        }
    }

    fn search_fields(self) -> &'static [&'static str]
    {
        match self
        {
            Self::Observations => &["c.record_id", "c.publisher", "c.product", "c.material_form"],
            Self::Products => &["c.publisher", "c.product", "c.laminate_manufacturer"],
            Self::Stackups => &["c.publisher", "c.source_stackup_id", "c.label"],
            Self::Sources => &["c.publisher", "c.title", "c.url"],
            Self::NativeTemplates => &["c.publisher", "c.template_key", "c.kind", "s.label"],
            Self::NativeComponents => &["c.publisher", "c.kind", "c.source_pointer"],
            Self::NativeEvidence => &["c.kind", "c.source_path", "c.source_pointer"],
        }
    }

    fn filter_text_fields(self) -> &'static [&'static str]
    {
        match self
        {
            Self::Observations => &["publisher", "product", "product_id", "stackup_id", "source_id",
                "dataset_role", "material_form", "value_type"],
            Self::Products => self.fields(),
            Self::Stackups => &["publisher", "source_stackup_id"],
            Self::Sources => &["publisher"],
            Self::NativeTemplates => &["publisher", "template_key", "stackup_id", "source_id", "kind"],
            Self::NativeComponents => &["publisher", "template_id", "stackup_id", "source_id", "kind"],
            Self::NativeEvidence => &["kind"],
        }
    }

    fn selection(self) -> String
    {
        let id = self.id();
        let mut columns = vec![format!("substr(c.{id},1,1025) AS {id}"), "substr(c.raw_sha256,1,65) AS raw_sha256".into()];
        columns.extend(self.fields().iter().map(|name| {
            if *name == "stackup_label" { "substr(s.label,1,513) AS stackup_label".into() }
            else { format!("substr(c.{name},1,513) AS {name}") }
        }));
        let prefix = if matches!(self, Self::NativeTemplates) { "s" } else { "c" };
        columns.extend(self.numbers().iter().map(|name| format!("{prefix}.{name} AS {name}")));
        if matches!(self, Self::NativeTemplates | Self::NativeComponents)
        {
            columns.push("substr(c.flags_json,1,8193) AS flags_json".into());
        }
        columns.join(",")
    }

    fn from(self) -> String
    {
        let join = if matches!(self, Self::NativeTemplates)
        {
            " LEFT JOIN stackups s ON s.stackup_id=c.stackup_id"
        }
        else
        {
            ""
        };
        format!("{} c{join}", self.table())
    }

    fn summary(self, database: &Connection, row: &Row) -> Result<Value>
    {
        let id: String = row.get(self.id())?;
        check_text(&id, 1024, false)?;
        let digest: String = row.get("raw_sha256")?;
        if !valid_digest(&digest)
        {
            return Err(Error::Integrity("카탈로그 원문 해시 형식이 다릅니다."));
        }
        let mut item = json!({"id":id,(self.id()):id,"raw_sha256":digest});
        let mut truncated = Vec::new();
        for &name in self.fields()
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
        for &name in self.numbers()
        {
            let value = match (row.get_ref(name)?, name)
            {
                (ValueRef::Integer(n @ (0 | 1)), "local_available" | "native_available") => json!(n == 1),
                (_, "local_available" | "native_available") => return Err(Error::Schema("카탈로그 가용성 값이 유효하지 않습니다.")),
                (ValueRef::Integer(n), _) => json!(n),
                (ValueRef::Real(n), _) if n.is_finite() => json!(n),
                (ValueRef::Null, _) => Value::Null,
                _ => return Err(Error::Schema("카탈로그 수치의 형식이 올바르지 않습니다.")),
            };
            item[name] = value;
        }
        let mut flags = match self
        {
            Self::Observations =>
            {
                let mut statement = database.prepare("SELECT substr(flag,1,513) FROM observation_flags
                    WHERE record_id=? ORDER BY flag LIMIT 65")?;
                statement.query_map([&id], |row| row.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?
            }
            Self::NativeTemplates | Self::NativeComponents =>
            {
                let flags: String = row.get("flags_json")?;
                if flags.chars().count() > 8192
                {
                    return Err(Error::Schema("검토 플래그가 허용 크기를 초과했습니다."));
                }
                serde_json::from_str::<Vec<String>>(&flags)?
            }
            _ => Vec::new(),
        };
        if flags.len() > 64 || flags.iter().any(|flag| flag.chars().count() > 512)
        {
            truncated.push("review_flags");
            flags.truncate(64);
            for flag in &mut flags
            {
                *flag = flag.chars().take(512).collect();
            }
        }
        compact(item, flags, truncated, self.fields())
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
    /// @brief 실행 설정 또는 작업 영역에서 선택한 경로만 사용한다.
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
                view["entities"] = json!(ENTITIES.map(Entity::table));
                view["counts"] = Value::Object(ENTITIES.into_iter().map(|entity| {
                    let name = entity.table();
                    (name.to_owned(), metadata["counts"][name].clone())
                }).collect());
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
                let (code, diagnostic, details) = match error
                {
                    Error::Schema("카탈로그 SQLite 인덱스의 열 또는 값 형식이 올바르지 않습니다.") =>
                        ("E_SCHEMA", "카탈로그 인덱스를 읽을 수 없거나 형식이 손상되었습니다.", json!({"state":state})),
                    _ =>
                    {
                        let (code, diagnostic) = message.split_once(' ').unwrap_or(("E_SCHEMA", &message));
                        let details = if state == "invalid" { json!({}) } else { json!({"state":state}) };
                        (code, diagnostic, details)
                    }
                };
                view["state"] = json!(state);
                view["diagnostic"] = json!({"code":code,"message":diagnostic,"details":details});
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
        let (mut conditions, mut arguments, frequency_scope) = filters(request.entity, &request.filters)?;
        if !request.query.is_empty()
        {
            let like = format!("%{}%", request.query.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
            let terms: Vec<_> = request.entity.search_fields().iter().map(|name| format!("{name} LIKE ? ESCAPE '\\'")).collect();
            conditions.push(format!("({})", terms.join(" OR ")));
            arguments.extend(std::iter::repeat_n(SqlValue::Text(like), terms.len()));
        }
        let table = request.entity.table();
        let source = request.entity.from();
        let clause = if conditions.is_empty() { String::new() } else { format!(" WHERE {}", conditions.join(" AND ")) };
        let mut response = json!({"catalog_id":metadata["catalog_id"],"entity":table,"readiness":"not_assessed",
            "offset":request.offset,"limit":limit,"items":[],"returned_count":0,"has_more":false,
            "next_offset":null,"limited_by_bytes":false});
        if request.include_total
        {
            let total: i64 = database.query_row(&format!("SELECT count(*) FROM {source}{clause}"),
                params_from_iter(&arguments), |row| row.get(0))?;
            response["total_count"] = json!(total);
        }
        if let Some(scope) = frequency_scope
        {
            response["frequency_scope"] = scope;
        }
        arguments.push(SqlValue::Integer((limit + 1) as i64));
        arguments.push(SqlValue::Integer(request.offset as i64));
        let order = if matches!(request.entity, Entity::NativeComponents) { "c.template_id,c.component_order," } else { "" };
        let mut statement = database.prepare(&format!("SELECT {} FROM {source}{clause} ORDER BY {order}c.{} LIMIT ? OFFSET ?",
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
            let item = request.entity.summary(&database, row)?;
            bytes += canonical_bytes(&item)?.len() + usize::from(!items.is_empty());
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
        let source = entity.from();
        let properties = if matches!(entity, Entity::Observations)
        {
            ",substr(c.properties_json,1,8193) AS properties_json"
        }
        else
        {
            ""
        };
        let mut statement = database.prepare(&format!(
            "SELECT {}{properties},length(c.raw_json) AS raw_length,substr(c.raw_json,?,?) AS raw_fragment
            FROM {source} WHERE c.{}=?", entity.selection(), entity.id()
        ))?;
        let mut rows = statement.query(rusqlite::params![(request.raw_offset + 1) as i64, limit as i64, request.id])?;
        let row = rows.next()?.ok_or(Error::Resource("요청한 카탈로그 항목이 없습니다."))?;
        let total: usize = row.get("raw_length")?;
        let text: String = row.get("raw_fragment")?;
        if request.raw_offset > total
        {
            return Err(Error::Schema("요청한 오프셋이 카탈로그 원문의 문자 수를 넘었습니다."));
        }
        let item = entity.summary(&database, row)?;
        let mut response = json!({"catalog_id":metadata["catalog_id"],"entity":table,"readiness":"not_assessed",
            "raw":{"format":"json","encoding":"utf-8","offset_unit":"unicode_codepoints","offset":request.raw_offset,
                "text":text,"total_characters":total,"sha256":item["raw_sha256"],"next_offset":null,"complete":false},"item":item});
        if !properties.is_empty()
        {
            let value: String = row.get("properties_json")?;
            if value.len() > 8192
            {
                return Err(Error::Schema("카탈로그 물성 표시가 허용 크기를 초과했습니다."));
            }
            let value: Value = serde_json::from_str(&value)?;
            if !value.is_object()
            {
                return Err(Error::Schema("카탈로그 물성 표시 객체가 필요합니다."));
            }
            response["properties"] = value;
        }
        while canonical_bytes(&response)?.len() > MAX_RESPONSE - 128
        {
            let raw = response["raw"]["text"].as_str().expect("원문 문자열이 필요합니다.");
            let length = raw.chars().count();
            if length <= 1
            {
                return Err(Error::Resource("카탈로그 상세 응답 크기가 상한을 넘었습니다."));
            }
            response["raw"]["text"] = json!(raw.chars().take(length / 2).collect::<String>());
        }
        let raw = response["raw"]["text"].as_str().expect("원문 문자열이 필요합니다.");
        let end = request.raw_offset + raw.chars().count();
        let complete = end == total;
        if request.raw_offset == 0 && complete && item["raw_sha256"].as_str() != Some(&sha256(raw.as_bytes()))
        {
            return Err(Error::Integrity("카탈로그 원문과 저장된 해시가 일치하지 않습니다."));
        }
        response["raw"]["next_offset"] = json!((!complete).then_some(end));
        response["raw"]["complete"] = json!(complete);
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
            return Err(Error::Version("지원하지 않는 카탈로그 DB 버전입니다."));
        }
        for table in ["meta", "observation_flags", "native_stackup_links"]
            .into_iter().chain(ENTITIES.map(Entity::table))
        {
            let declared = database.query_row(
                "SELECT sql FROM sqlite_schema WHERE name=? AND type='table'", [table], |row| row.get::<_, String>(0)
            ).optional()?;
            if !declared.as_deref().is_some_and(|sql| sql.starts_with("CREATE TABLE "))
            {
                return Err(Error::Schema("카탈로그 일반 테이블이 없습니다."));
            }
        }
        for entity in ENTITIES
        {
            database.prepare(&format!("SELECT {},c.raw_json FROM {} LIMIT 0", entity.selection(), entity.from()))?;
        }
        database.prepare("SELECT record_id,flag FROM observation_flags LIMIT 0")?;
        database.prepare("SELECT template_id,stackup_id,relation,reason FROM native_stackup_links LIMIT 0")?;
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
        if ENTITIES.iter().any(|entity| !metadata["counts"][entity.table()].is_u64())
        {
            return Err(Error::Schema("카탈로그 개체별 건수가 필요합니다."));
        }
        Ok((database, metadata))
    }
}

fn filters(entity: Entity, filters: &Map<String, Value>) -> Result<(Vec<String>, Vec<SqlValue>, Option<Value>)>
{
    let mut conditions = Vec::new();
    let mut arguments = Vec::new();
    for (field, value) in filters
    {
        if entity.filter_text_fields().contains(&field.as_str())
        {
            conditions.push(format!("c.{field}=?"));
            arguments.push(filter_text(value)?);
            continue;
        }
        let (sql, bound) = match (entity, field.as_str())
        {
            (Entity::Observations, "frequency_ghz" | "frequency_property" | "frequency_mode") => continue,
            (Entity::Observations, "review_flag") =>
            {
                ("EXISTS (SELECT 1 FROM observation_flags f WHERE f.record_id=c.record_id AND f.flag=?)",
                    filter_text(value)?)
            }
            (Entity::NativeTemplates | Entity::NativeComponents, "review_flag") =>
            {
                ("EXISTS (SELECT 1 FROM json_each(c.flags_json) f WHERE f.value=?)", filter_text(value)?)
            }
            (Entity::Observations, "layer_count") =>
            {
                ("EXISTS (SELECT 1 FROM stackups s WHERE s.stackup_id=c.stackup_id AND s.layer_count=?)",
                    filter_integer(value, 1)?)
            }
            (Entity::Stackups, "layer_count") => ("c.layer_count=?", filter_integer(value, 1)?),
            (Entity::NativeComponents, "component_order") => ("c.component_order=?", filter_integer(value, 0)?),
            (Entity::Observations, "thickness_mm") => ("c.thickness_mm=?", filter_number(value)?),
            (Entity::Observations, "thickness_min_mm") => ("c.thickness_mm>=?", filter_number(value)?),
            (Entity::Observations, "thickness_max_mm") => ("c.thickness_mm<=?", filter_number(value)?),
            (Entity::Stackups, "nominal_thickness_mm") => ("c.nominal_thickness_mm=?", filter_number(value)?),
            (Entity::Stackups, "nominal_thickness_min_mm") => ("c.nominal_thickness_mm>=?", filter_number(value)?),
            (Entity::Stackups, "nominal_thickness_max_mm") => ("c.nominal_thickness_mm<=?", filter_number(value)?),
            (Entity::Stackups, "native_available") => ("c.native_available=?", filter_boolean(value)?),
            (Entity::Sources, "local_available") => ("c.local_available=?", filter_boolean(value)?),
            _ => return Err(Error::Schema("이 카탈로그 개체에서 지원하지 않는 필터입니다.")),
        };
        conditions.push(sql.to_owned());
        arguments.push(bound);
    }
    for (minimum, maximum) in [
        ("thickness_min_mm", "thickness_max_mm"), ("nominal_thickness_min_mm", "nominal_thickness_max_mm"),
    ]
    {
        if filters.get(minimum).and_then(Value::as_f64).zip(filters.get(maximum).and_then(Value::as_f64))
            .is_some_and(|(minimum, maximum)| minimum > maximum)
        {
            return Err(Error::Schema("두께 검색의 최솟값이 최댓값보다 큽니다."));
        }
    }
    let mut scope = None;
    if matches!(entity, Entity::Observations)
    {
        scope = frequency_conditions(filters, &mut conditions, &mut arguments)?;
    }
    Ok((conditions, arguments, scope))
}

fn frequency_conditions(filters: &Map<String, Value>, conditions: &mut Vec<String>, arguments: &mut Vec<SqlValue>) -> Result<Option<Value>>
{
    let fields = (filters.get("frequency_ghz"), filters.get("frequency_property"), filters.get("frequency_mode"));
    let (frequency, property, mode) = match fields
    {
        (None, None, None) => return Ok(None),
        (Some(frequency), Some(property), mode) => (filter_number(frequency)?, property.as_str(), mode),
        _ => return Err(Error::Schema("주파수 검색에는 주파수와 물성 종류가 필요합니다.")),
    };
    let Some(property @ ("record" | "dk" | "df")) = property else
    {
        return Err(Error::Schema("주파수 검색 물성에는 record, dk 또는 df가 필요합니다."));
    };
    let mode = mode.map_or(Some("exact"), Value::as_str);
    let Some(mode @ ("exact" | "contains")) = mode else
    {
        return Err(Error::Schema("주파수 검색 방식에는 exact 또는 contains가 필요합니다."));
    };
    let meaning = match property
    {
        "dk" =>
        {
            conditions.push("(c.dk IS NOT NULL OR c.dk_min IS NOT NULL OR c.dk_max IS NOT NULL)".into());
            "dk_present_record_frequency"
        }
        "df" =>
        {
            conditions.push("(c.df IS NOT NULL OR c.df_min IS NOT NULL OR c.df_max IS NOT NULL)".into());
            "explicit_df_point_only"
        }
        _ => "record_frequency_not_property_assignment",
    };
    if property == "df"
    {
        conditions.push("c.df_frequency_ghz=?".into());
        arguments.push(frequency);
    }
    else if mode == "contains"
    {
        conditions.push("(c.frequency_ghz=? OR (c.frequency_min_ghz<=? AND c.frequency_max_ghz>=?))".into());
        arguments.extend(std::iter::repeat_n(frequency, 3));
    }
    else
    {
        conditions.push("c.frequency_ghz=?".into());
        arguments.push(frequency);
    }
    Ok(Some(json!({"property":property,"mode":mode,"meaning":meaning,"interpolated":false})))
}

fn filter_text(value: &Value) -> Result<SqlValue>
{
    let value = value.as_str().ok_or(Error::Schema("카탈로그 필터에 문자열이 필요합니다."))?;
    check_text(value, 512, false)?;
    Ok(SqlValue::Text(value.to_owned()))
}

fn filter_number(value: &Value) -> Result<SqlValue>
{
    value.as_f64().filter(|value| value.is_finite() && *value > 0.0).map(SqlValue::Real)
        .ok_or(Error::Schema("카탈로그 필터에는 유한한 양수가 필요합니다."))
}

fn filter_integer(value: &Value, minimum: i64) -> Result<SqlValue>
{
    value.as_i64().filter(|value| (minimum..=1_000_000).contains(value)).map(SqlValue::Integer)
        .ok_or(Error::Schema("층수 또는 구성 순서 필터가 허용 범위를 벗어났습니다."))
}

fn filter_boolean(value: &Value) -> Result<SqlValue>
{
    value.as_bool().map(|value| SqlValue::Integer(i64::from(value)))
        .ok_or(Error::Schema("카탈로그 가용성 필터에는 불리언이 필요합니다."))
}

fn compact(mut item: Value, mut flags: Vec<String>, mut truncated: Vec<&'static str>, fields: &[&'static str]) -> Result<Value>
{
    item["review_flags"] = json!(flags);
    item["truncated_fields"] = json!(truncated);
    for limit in [256, 128, 64]
    {
        if canonical_bytes(&item)?.len() <= 12 * 1024
        {
            return Ok(item);
        }
        for field in fields.iter().filter(|field| !field.ends_with("_id") && !field.ends_with("_sha256"))
        {
            if let Some(value) = item[*field].as_str().filter(|value| value.chars().count() > limit)
            {
                item[*field] = json!(value.chars().take(limit).collect::<String>());
                if !truncated.contains(field)
                {
                    truncated.push(field);
                }
            }
        }
        if flags.len() > 8 || flags.iter().any(|flag| flag.chars().count() > limit)
        {
            flags.truncate(8);
            for flag in &mut flags
            {
                *flag = flag.chars().take(limit).collect();
            }
            if !truncated.contains(&"review_flags")
            {
                truncated.push("review_flags");
            }
        }
        item["review_flags"] = json!(flags);
        item["truncated_fields"] = json!(truncated);
    }
    if canonical_bytes(&item)?.len() > 12 * 1024
    {
        return Err(Error::Schema("카탈로그 요약 크기가 상한을 넘었습니다."));
    }
    Ok(item)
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
