//! @brief 채택 기록에 보존한 문헌의 원문 위치와 초기식의 조건을 출처 표에 보충한다.

use super::rows;
use crate::project::project_evidence::display;
use serde_json::{Value, json};

#[cfg(test)]
mod tests;

/// @brief 현재 내장 카드나 외부 파일에서 조건을 추정하지 않고 채택한 사본을 사용한다.
pub(super) fn append(record: &Value, notes: &mut Vec<Value>, assumptions: &mut Vec<Value>)
{
    let evidence = &record["card"]["evidence"];
    for (key, label) in [("path", "원문 PDF 경로"), ("sha256", "원문 PDF SHA-256"), ("locator", "원문 위치")]
    {
        if let Some(text) = evidence[key].as_str().filter(|text| !text.is_empty())
        {
            notes.push(json!(format!("{label} {text}")));
        }
    }
    for conflict in rows(&evidence["source_conflicts"])
    {
        assumptions.push(json!(format!("원문 불일치 · {}", display(conflict))));
    }
    let estimate = &record["initial_estimate"];
    if !estimate.is_object()
    {
        return;
    }
    let recipe = &estimate["recipe"];
    let verified = match estimate["conditions_verified"].as_bool()
    {
        Some(true) => "확인 기록 있음",
        Some(false) => "미검증",
        None => "미정",
    };
    assumptions.push(json!(format!("초기식 · {} · {}", display(&recipe["label"]), display(&estimate["frequency"]))));
    assumptions.push(json!(format!("채택 당시 조건 확인 · {verified}")));
    if let Some(text) = estimate["request"]["assumption"].as_str()
    {
        assumptions.push(json!(format!("사용자 가정 · {text}")));
    }
    for condition in rows(&recipe["conditions"])
    {
        assumptions.push(json!(format!("초기식 조건 · {}", display(condition))));
    }
}
