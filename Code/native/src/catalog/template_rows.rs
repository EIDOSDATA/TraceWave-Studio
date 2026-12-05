//! @brief 제조사 템플릿의 원본 행과 지정 JSON 위치의 부분사본을 검증한다.

use super::*;
use crate::canonical::catalog_bytes;
use std::collections::BTreeSet;

const MAX_ROW: usize = 256 * 1024;
const MAX_INPUT: usize = 1024 * 1024;

pub(super) struct TemplateRow
{
    pub id: String,
    pub parent: Option<String>,
    pub order: Option<usize>,
    pub stackup_id: Option<String>,
    pub template_key: Option<String>,
    pub publisher: String,
    pub kind: String,
    pub source_id: String,
    pub source_path: String,
    pub source_pointer: String,
    pub source_sha256: String,
    pub raw_sha256: String,
    pub flags: String,
    pub raw: Value,
    pub(super) bytes: usize,
}

impl SelectionReader
{
    pub(super) fn template(&self, id: &str) -> Result<(TemplateRow, Vec<TemplateRow>)>
    {
        check_text(id, 256, false)?;
        let template = self.database.query_row(
            "SELECT template_id,NULL,NULL,substr(publisher,1,257),substr(kind,1,257),substr(source_id,1,257),
                substr(source_path,1,1025),substr(source_pointer,1,257),substr(source_sha256,1,65),substr(raw_sha256,1,65),
                substr(flags_json,1,8193),CASE WHEN length(CAST(raw_json AS BLOB))<=?2 THEN raw_json END,
                substr(stackup_id,1,257),substr(template_key,1,513)
             FROM native_templates WHERE template_id=?1", rusqlite::params![id, MAX_ROW], raw_row,
        ).optional()?.ok_or(Error::Resource("선택한 제조사 템플릿이 없습니다."))??;
        let mut statement = self.database.prepare(
            "SELECT component_id,template_id,component_order,substr(publisher,1,257),substr(kind,1,257),substr(source_id,1,257),
                substr(source_path,1,1025),substr(source_pointer,1,257),substr(source_sha256,1,65),substr(raw_sha256,1,65),
                substr(flags_json,1,8193),CASE WHEN length(CAST(raw_json AS BLOB))<=?2 THEN raw_json END,
                substr(stackup_id,1,257),NULL
             FROM native_components WHERE template_id=?1 ORDER BY component_order,component_id LIMIT 257",
        )?;
        let components = statement.query_map(rusqlite::params![id, MAX_ROW], raw_row)?;
        let mut result = Vec::new();
        let mut bytes = template.bytes;
        for component in components
        {
            let component = component??;
            bytes += component.bytes;
            if result.len() == 256 || bytes > MAX_INPUT
            {
                return Err(Error::Resource("제조사 템플릿의 구성행 수 또는 원문 읽기 상한을 초과했습니다."));
            }
            result.push(component);
        }
        Ok((template, result))
    }

    /// @brief 원시 템플릿의 일부분을 원문 해시 및 정확한 위치와 함께 증거로 고정한다.
    pub(super) fn capture_projection(&mut self, row: &TemplateRow, pointers: &[String]) -> Result<String>
    {
        let pointers: BTreeSet<_> = pointers.iter().map(String::as_str).collect();
        let raw = projection(&row.raw, &pointers)?;
        let catalog = &self.catalog()["catalog_id"];
        let entity = if row.parent.is_some() {"native_components"} else {"native_templates"};
        let origin = json!({"source_id":row.source_id,"path":row.source_path,"pointer":row.source_pointer,"sha256":row.source_sha256});
        let digest = sha256(raw.as_bytes());
        let id = format!("evidence:{}",sha256(&canonical_bytes(&json!([
            "evidence",catalog,entity,row.id,"projection",pointers,digest,origin,
        ]))?));
        self.save_evidence(json!({"id":id,"entity":entity,"item_id":row.id,"scope":"projection","pointers":pointers,
            "original_sha256":row.raw_sha256,"snapshot_sha256":digest,"raw_json":raw,"origin":origin}))?;
        Ok(id)
    }
}

pub(super) fn projection(raw: &Value, pointers: &BTreeSet<&str>) -> Result<String>
{
    if pointers.is_empty() || pointers.len() > 64
    {
        return Err(Error::Resource("적층 원문 사본당 JSON 위치를 1~64개 지정하십시오."));
    }
    let mut values = Map::new();
    let mut missing = Vec::new();
    for &pointer in pointers
    {
        validate_pointer(pointer)?;
        if let Some(value) = raw.pointer(pointer)
        {
            values.insert(pointer.to_owned(), value.clone());
        }
        else
        {
            missing.push(pointer);
        }
    }
    let bytes = catalog_bytes(&json!({"values":values,"missing":missing}))?;
    let raw = String::from_utf8(bytes).expect("JSON 출력은 UTF-8입니다.");
    if raw.len() > 8192 || raw.chars().count() > 4096
    {
        return Err(Error::Resource("적층 원문 부분사본 하나의 크기 상한을 초과했습니다."));
    }
    Ok(raw)
}

fn raw_row(row: &Row<'_>) -> rusqlite::Result<Result<TemplateRow>>
{
    let text: Option<String> = row.get(11)?;
    let Some(text) = text else
    {
        return Ok(Err(Error::Resource("제조사 원문 한 행의 크기 상한을 초과했습니다.")));
    };
    let data = TemplateRow {id:row.get(0)?,parent:row.get(1)?,order:row.get(2)?,publisher:row.get(3)?,kind:row.get(4)?,
        source_id:row.get(5)?,source_path:row.get(6)?,source_pointer:row.get(7)?,source_sha256:row.get(8)?,raw_sha256:row.get(9)?,
        flags:row.get(10)?,raw:Value::Null,bytes:text.len(),stackup_id:row.get(12)?,template_key:row.get(13)?};
    Ok(check_raw(data, &text))
}

fn check_raw(mut row: TemplateRow, text: &str) -> Result<TemplateRow>
{
    for value in [&row.id, &row.publisher, &row.kind, &row.source_id]
    {
        check_text(value, 256, false)?;
    }
    check_text(&row.source_path, 1024, false)?;
    crate::archive::validate_path(&row.source_path)?;
    validate_pointer(&row.source_pointer)?;
    if !crate::archive::valid_digest(&row.source_sha256) || sha256(text.as_bytes()) != row.raw_sha256
    {
        return Err(Error::Integrity("제조업체 적층 원문과 봉인 해시가 일치하지 않습니다."));
    }
    row.raw = serde_json::from_str(text)?;
    if catalog_bytes(&row.raw)? != text.as_bytes()
    {
        return Err(Error::Integrity("제조업체 적층 원문의 정규 바이트가 다릅니다."));
    }
    Ok(row)
}

fn validate_pointer(pointer: &str) -> Result<()>
{
    if pointer.chars().count() > 256 || (!pointer.is_empty() && !pointer.starts_with('/'))
        || pointer.bytes().zip(pointer.bytes().skip(1).chain([0])).any(|(head, next)| head == b'~' && !matches!(next,b'0'|b'1'))
    {
        return Err(Error::Schema("제조사 원문의 JSON 위치 형식이 올바르지 않습니다."));
    }
    Ok(())
}
