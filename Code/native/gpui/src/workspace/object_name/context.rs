//! @brief 이름 편집 대상과 같은 개정에서 도형의 종류와 소속 층을 읽는다.

use serde_json::Value;
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

#[cfg(test)]
mod tests;

/// @brief 투영에서 생략된 도형도 원본 식별자로 찾아 이름을 편집할 수 있게 한다.
pub(super) fn geometry_context(project: &Project, revision: Uuid, id: Uuid) -> Result<String>
{
    describe(&project.read_revision(revision)?, id)
}

/// @brief 관련 도체 목록과 같은 명칭을 사용하고 비아는 지정한 양 끝층을 순서대로 표시한다.
fn describe(document: &Value, id: Uuid) -> Result<String>
{
    let geometry = document["geometry"].as_array().ok_or(Error::Integrity("개정의 도형 목록을 읽을 수 없습니다."))?;
    let identity = id.to_string();
    let row = geometry.iter().find(|row| row["id"] == identity)
        .ok_or(Error::Conflict("이름을 변경할 도형이 선택한 개정에 없습니다."))?;
    let start = layer_name(document, &row["layer_id"]);
    let kind = match row["kind"].as_str()
    {
        Some("line_path") => "선",
        Some("arc_path") => "원호",
        Some("planar_region") => "영역",
        Some("pad") => "패드",
        Some("via") =>
        {
            let end = layer_name(document, &row["end_layer_id"]);
            return Ok(format!("비아 · {start} → {end}"));
        }
        _ => "도체",
    };
    Ok(format!("{kind} · {start}"))
}

/// @brief 층 참조가 없을 때와 원문에서 해당 층을 찾지 못한 경우를 구별한다.
fn layer_name<'a>(document: &'a Value, layer: &Value) -> &'a str
{
    if layer.is_null()
    {
        return "층 미지정";
    }
    let Some(id) = layer.as_str() else
    {
        return "층 확인 불가";
    };
    let Some(row) = document["stackup"].as_array().and_then(|layers| layers.iter().find(|row| row["id"] == id)) else
    {
        return "층 확인 불가";
    };
    row["name"].as_str().filter(|name| !name.trim().is_empty()).unwrap_or("층 이름 미지정")
}
