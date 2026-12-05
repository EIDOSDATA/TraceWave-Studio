//! @brief 공개 제조사 자료에서 검증된 SQLite 카탈로그를 원자적으로 생성한다.

use super::{Catalog, ENTITIES, IMPORT, SCHEMA, valid_digest};
use crate::{Error, Result, canonical::{catalog_bytes, sha256}};
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

mod observations;
mod projection;
mod source;
mod vendor;

const SQL: &str = include_str!("schema.sql");

/// @brief 입력 해시와 SQLite 무결성을 확인한 뒤 새 카탈로그를 한 번에 발행한다.
pub fn build_pcb_catalog(source_path: &Path, output_path: &Path, replace: bool) -> Result<Value>
{
    let mut input = source::Package::open(source_path)?;
    let output = destination(&input.root,output_path)?;
    let output_display = display_path(&output)?;
    input.refuse_shared_output(&output)?;
    let previous = if output.exists()
    {
        if !replace
        {
            return Err(Error::Conflict("기존 카탈로그를 교체하려면 명시적으로 --replace를 지정하십시오."));
        }
        Catalog::new(Some(&output)).connection()?;
        Some(source::file_digest(&output)?)
    }
    else
    {
        None
    };
    let index = input.json(observations::INDEX,128*1024*1024)?;
    if index["schema"] != "rfad.reference.observations/1"
    {
        return Err(Error::Version("지원하지 않는 관측 인덱스입니다."));
    }
    if index["record_count"].as_u64().is_none()
        || !index["canonical_sha256"].as_str().is_some_and(valid_digest)
    {
        return Err(Error::Schema("관측 총수 또는 정규 SHA-256이 유효하지 않습니다."));
    }

    let parent = output.parent().ok_or(Error::Schema("카탈로그 출력의 상위 폴더가 필요합니다."))?;
    fs::create_dir_all(parent)?;
    if output != destination(&input.root,output_path)?
    {
        return Err(Error::Conflict("구축 중 카탈로그 출력 경로가 변경되었습니다."));
    }
    let temporary = tempfile::Builder::new().prefix(".catalog-").suffix(".sqlite").tempfile_in(parent)?;
    let mut metadata = write_database(&temporary,&mut input,&index)?;
    input.verify_unchanged()?;
    temporary.as_file().sync_all()?;
    let bytes = temporary.as_file().metadata()?.len();
    let digest = source::file_digest(temporary.path())?;

    if output != destination(&input.root,output_path)?
    {
        return Err(Error::Conflict("구축 중 카탈로그 출력 경로가 변경되었습니다."));
    }
    if let Some(previous) = previous
    {
        input.refuse_shared_output(&output)?;
        if !output.is_file() || source::file_digest(&output)? != previous
        {
            return Err(Error::Conflict("구축 중 기존 카탈로그가 변경되었습니다."));
        }
        temporary.persist(&output).map_err(|error| error.error)?;
    }
    else
    {
        temporary.persist_noclobber(&output).map_err(|error| error.error)?;
    }
    metadata["output"] = json!(output_display);
    metadata["output_bytes"] = json!(bytes);
    metadata["output_sha256"] = json!(digest);
    Ok(metadata)
}

fn destination(source: &Path, path: &Path) -> Result<PathBuf>
{
    let absolute = std::path::absolute(path)?;
    if fs::symlink_metadata(&absolute).is_ok_and(|metadata| metadata.is_symlink())
    {
        return Err(Error::Conflict("카탈로그 출력에 심볼릭 링크를 사용할 수 없습니다."));
    }
    let resolved = source::resolved(&absolute)?;
    if resolved.starts_with(source) || resolved.is_dir()
    {
        return Err(Error::Conflict("출력은 원문 패키지 밖의 별도 파일이어야 합니다."));
    }
    Ok(resolved)
}

fn write_database(temporary: &NamedTempFile, input: &mut source::Package, index: &Value) -> Result<Value>
{
    let mut database = Connection::open_with_flags(temporary.path(), OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    database.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA cache_size=-8192; PRAGMA temp_store=FILE;        PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF;")?;
    // @brief 대량 행을 모두 삽입한 뒤 같은 스키마의 조회 인덱스를 만든다.
    let schema = SQL.replace("\r\n","\n");
    let indexes = schema.find("CREATE INDEX").expect("카탈로그 조회 인덱스의 SQL이 필요합니다.");
    let transaction = database.transaction()?;
    transaction.execute_batch(&schema[..indexes])?;
    observations::sources(&transaction,input)?;
    let mut counts = observations::read(&transaction,input,index)?;
    let native = vendor::import(&transaction,input)?;
    transaction.execute_batch(&schema[indexes..])?;
    for entity in ENTITIES
    {
        let table = entity.table();
        let count: u64 = transaction.query_row(&format!("SELECT count(*) FROM {table}"),[],|row| row.get(0))?;
        counts[table] = json!(count);
    }
    let canonical = &index["canonical_sha256"];
    let catalog_id = stable_id("catalog",&[json!(SCHEMA),json!(IMPORT),json!(input.manifest_sha256),canonical.clone()])?;
    let index_sha = input.file(observations::INDEX)?.sha256.clone();
    let created_at = OffsetDateTime::now_utc().format(&Rfc3339).map_err(|_| Error::Schema("카탈로그 생성 시각을 표시할 수 없습니다."))?;
    let meta = json!({"schema":SCHEMA,"import_version":IMPORT,"catalog_id":catalog_id,
        "source_root":display_path(&input.root)?,"source_index_sha256":index_sha,"source_canonical_sha256":canonical,
        "source_manifest_sha256":input.manifest_sha256,"created_at":created_at,"counts":counts,
        "readiness":"not_assessed","review_meaning":projection::REVIEW_MEANING,"native_import":native});
    {
        let mut statement = transaction.prepare("INSERT INTO meta(key,value) VALUES (?,?)")?;
        for (name,value) in meta.as_object().expect("카탈로그 메타데이터는 object입니다.")
        {
            statement.execute(params![name,encoded(value)?])?;
        }
    }
    if transaction.prepare("PRAGMA foreign_key_check")?.exists([])?
    {
        return Err(Error::Integrity("카탈로그 외래 키가 일치하지 않습니다."));
    }
    let integrity: String = transaction.query_row("PRAGMA integrity_check",[],|row| row.get(0))?;
    if integrity != "ok"
    {
        return Err(Error::Integrity("카탈로그 SQLite 무결성 검사가 실패했습니다."));
    }
    transaction.commit()?;
    database.close().map_err(|(_,error)| error)?;
    Ok(meta)
}

/// @brief 파일 경로의 Windows 확장 접두어를 제외한 사용자 경로를 보고서에 표시한다.
fn display_path(path: &Path) -> Result<String>
{
    let native = path.to_str().ok_or(Error::Schema("카탈로그 경로는 UTF-8이어야 합니다."))?;
    #[cfg(windows)]
    {
        if let Some(network) = native.strip_prefix(r"\\?\UNC\")
        {
            return Ok(format!(r"\\{network}"));
        }
        return Ok(native.strip_prefix(r"\\?\").unwrap_or(native).to_owned());
    }
    #[cfg(not(windows))]
    Ok(native.to_owned())
}

fn encoded(value: &Value) -> Result<String>
{
    String::from_utf8(catalog_bytes(value)?).map_err(|_| Error::Schema("카탈로그의 원문은 UTF-8이어야 합니다."))
}

fn encoded_hash(value: &Value) -> Result<(String,String)>
{
    let raw = encoded(value)?;
    let hash = sha256(raw.as_bytes());
    Ok((raw,hash))
}

pub(super) fn stable_id(kind: &str, parts: &[Value]) -> Result<String>
{
    let identity = std::iter::once(json!(kind)).chain(parts.iter().cloned()).collect();
    let hash = sha256(&catalog_bytes(&Value::Array(identity))?);
    Ok(format!("{kind}:{hash}"))
}

fn sql_value(value: &Value) -> Result<SqlValue>
{
    match value
    {
        Value::Null => Ok(SqlValue::Null),
        Value::Bool(value) => Ok(SqlValue::Integer(i64::from(*value))),
        Value::String(value) => Ok(SqlValue::Text(value.clone())),
        Value::Number(value) if value.is_f64() => value.as_f64().map(SqlValue::Real)
            .ok_or(Error::Schema("SQLite에 넣을 유한 실수가 필요합니다.")),
        Value::Number(value) => value.as_i64().map(SqlValue::Integer)
            .ok_or(Error::Schema("SQLite 정수의 저장 범위를 초과했습니다.")),
        _ => Err(Error::Schema("SQLite 인덱스의 조회 열은 스칼라여야 합니다.")),
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 원문과 같은 파일 및 무결성이 달라진 입력의 교체 요청을 거절한다.
    #[test]
    fn catalog_build_keeps_sealed_input_and_previous_output()
    {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("카탈로그 원문");
        fs::create_dir_all(source.join("data/observations")).unwrap();
        fs::create_dir(source.join("catalog")).unwrap();
        let index = json!({"schema":"rfad.reference.observations/1","partitions":[],"record_count":0,
            "canonical_sha256":sha256(&[])});
        let paths = [(observations::INDEX,index),("catalog/sources.json",json!([])),("catalog/schema.json",json!({"fields":[]}))];
        let mut manifest = Vec::new();
        for (path,value) in paths
        {
            let bytes = catalog_bytes(&value).unwrap();
            fs::write(source.join(path),&bytes).unwrap();
            manifest.push(json!({"path":path,"bytes":bytes.len(),"sha256":sha256(&bytes)}));
        }
        let manifest = json!({"schema":"rfad.reference.file-manifest/1","files":manifest});
        let manifest_path = source.join(source::MANIFEST);
        fs::write(&manifest_path,catalog_bytes(&manifest).unwrap()).unwrap();
        let output = directory.path().join("새 폴더/카탈로그.sqlite");
        let first = build_pcb_catalog(&source,&output,false).unwrap();
        assert_eq!(Catalog::new(Some(&output)).status()["catalog_id"],first["catalog_id"]);
        assert!(matches!(build_pcb_catalog(&source,&output,false),Err(Error::Conflict(_))));
        assert!(matches!(build_pcb_catalog(&source,&source.join("출력.sqlite"),false),Err(Error::Conflict(_))));
        let alias = directory.path().join("원문과 같은 파일.sqlite");
        fs::hard_link(&manifest_path,&alias).unwrap();
        assert!(matches!(build_pcb_catalog(&source,&alias,true),Err(Error::Conflict(_))));
        assert_eq!(fs::read(&manifest_path).unwrap(),catalog_bytes(&manifest).unwrap());
        let data = source.join(observations::INDEX);
        let original = fs::read(&data).unwrap();
        fs::write(&data,b"{}").unwrap();
        assert!(matches!(build_pcb_catalog(&source,&output,true),Err(Error::Integrity(_))));
        assert_eq!(source::file_digest(&output).unwrap(),first["output_sha256"]);
        fs::write(data,original).unwrap();
        let second = build_pcb_catalog(&source,&output,true).unwrap();
        assert_eq!(second["catalog_id"],first["catalog_id"]);
        assert_eq!(source::file_digest(&output).unwrap(),second["output_sha256"]);
    }
}
