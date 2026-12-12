//! @brief P10의 입력 경로와 도체 이름을 검사에 사용한 편집 개정에서만 연결한다.

use super::rows;
use crate::project::canvas_scene;
use crate::{Error, Result};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

#[cfg(test)]
mod tests;

/// @brief 공개 입력 진단의 필드 경로가 한 도체의 입력을 명시할 때만 해당 UUID를 찾는다.
fn owner(row: &Value) -> Option<&str>
{
    let field = row["details"]["field_path"].as_str()?;
    if row["field_paths"][0] != field
    {
        return None;
    }
    let (identity, key) = field.strip_prefix("geometry.")?.split_once('.')?;
    if key.is_empty() || Uuid::parse_str(identity).is_err()
    {
        return None;
    }
    Some(identity)
}

/// @brief 원래 규칙의 대상과 순서는 유지하고 대상이 없던 도체 입력에만 위치를 보충한다.
/// @param document 현재 저장 여부와 무관하게 검사할 때 읽었던 원본이다.
/// @param report 공개 결과에서 분리한 데스크톱 문제 목록이다.
pub(super) fn attach_locations(document: &Value, report: &mut Value) -> Result<()>
{
    if report["revision_id"] != document["revision_id"] || report["revision_id"].is_null()
    {
        return Err(Error::Conflict("문제 위치와 검사 입력의 개정이 다릅니다. 현재 입력을 다시 검사하십시오."));
    }
    let mut labels = canvas_scene::labels(rows(&document["geometry"]))?;
    let diagnostics = report["diagnostics"].as_array_mut().ok_or(Error::Integrity("검사 진단 목록이 없습니다."))?;
    for row in diagnostics.iter_mut()
    {
        if row["entity_ids"].as_array().is_some_and(Vec::is_empty)
            && let Some(identity) = owner(row).filter(|identity| labels.contains_key(*identity))
        {
            row["entity_ids"] = json!([identity]);
        }
    }
    let selected: BTreeSet<_> = diagnostics.iter().flat_map(|row| rows(&row["entity_ids"]))
        .filter_map(Value::as_str).collect();
    labels.retain(|identity, _| selected.contains(identity.as_str()));
    report["conductor_labels"] = json!(labels);
    Ok(())
}
