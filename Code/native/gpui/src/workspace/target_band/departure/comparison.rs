//! @brief 대역과 한계는 실제 표시 순서로 묶고 명시 표본은 번호로 구별한다.

#[cfg(test)]
mod tests;

use super::super::{FREQUENCIES, criteria::METRICS, field, project_field, rows};
use super::Comparison;
use serde_json::Value;

/// @brief 기존 목표에 없는 항목과 미정인 값, 사용자가 비운 입력을 서로 구별한다.
fn display(info: &Value, value: &Value) -> String
{
    if let Some(choice) = rows(&info["choices"]).iter().find(|item| &item["value"] == value)
        && let Some(name) = choice["label"].as_str()
    {
        return name.to_owned();
    }
    match value
    {
        Value::Null => "미정".to_owned(),
        Value::String(text) if text.is_empty() => "미정".to_owned(),
        Value::String(text) => text.clone(),
        _ => value.to_string(),
    }
}

/// @brief 직접 입력으로 전환한 경우 수치 입력이 비어 있으면 빈 입력으로 보인다.
fn limit(mode: &Value, value: &Value) -> String
{
    match mode.as_str()
    {
        Some("absent") => "지정 안 함".to_owned(),
        Some("missing") => "미정".to_owned(),
        Some("value") => value.as_str().unwrap_or_default().to_owned(),
        _ => "—".to_owned(),
    }
}

/// @brief 비교 방향과 단위를 값에 붙인 상태로 한 지표를 한 행에 표시한다.
fn compare_limits(result: &mut Vec<Comparison>, saved: &Value, updated: &Value)
{
    for (metric, title) in METRICS
    {
        let mode = format!("criteria.{metric}.mode");
        let key = format!("criteria.{metric}.value");
        let before = field(saved, &mode);
        let original = field(saved, &key);
        let after = updated.get(&mode).unwrap_or(before);
        let current = updated.get(&key).unwrap_or(original);
        if before == after && original == current
        {
            continue;
        }
        let label = project_field(saved, &key)["label"].as_str().unwrap_or(title)
            .replace("(1, ", "(비율, ");
        result.push((label, limit(before, original), limit(after, current)));
    }
}

/// @brief 행을 추가하거나 삭제한 위치와 같은 번호에서 값이 달라진 표본만 비교한다.
fn compare_samples(result: &mut Vec<Comparison>, previous: &[Value], current: &[Value])
{
    for index in 0..previous.len().max(current.len())
    {
        let old = previous.get(index);
        let new = current.get(index);
        if old == new
        {
            continue;
        }
        let before = old.and_then(Value::as_str).unwrap_or("없음");
        let after = new.and_then(Value::as_str).unwrap_or("삭제");
        result.push((format!("명시 표본 {}번", index + 1), before.to_owned(), after.to_owned()));
    }
}

/// @brief 사용자가 보는 주파수 행을 우선하고 저장 명령의 수량 하위 키는 중복 표시하지 않는다.
pub(super) fn compare_fields(
    saved: &Value, updated: &Value, mut result: Vec<Comparison>, reason: &str,
) -> Vec<Comparison>
{
    compare_limits(&mut result, saved, updated);
    if let Some(values) = updated.as_object()
    {
        for (key, value) in values
        {
            if key == "sampling.explicit" || key.starts_with("criteria.")
                || FREQUENCIES.iter().any(|(path, _)| key.strip_prefix(path).is_some_and(|suffix| suffix.starts_with('.')))
            {
                continue;
            }
            let info = project_field(saved, key);
            if &info["value"] == value
            {
                continue;
            }
            let fallback = match key.as_str()
            {
                "name" => "목표 이름",
                "sampling.kind" => "주파수 표본 방식",
                "sampling.count" => "등간격 표본 수",
                _ => key,
            };
            let name = info["label"].as_str().unwrap_or(fallback);
            let current = match (key.as_str(), value.as_str())
            {
                ("sampling.kind", Some("linear")) => "등간격".to_owned(),
                ("sampling.kind", Some("explicit")) => "명시 표본".to_owned(),
                _ => display(info, value),
            };
            result.push((name.to_owned(), display(info, &info["value"]), current));
        }
    }
    if let Some(current) = updated["sampling.explicit"].as_array()
    {
        compare_samples(&mut result, rows(field(saved, "sampling.explicit")), current);
    }
    if !reason.is_empty()
    {
        result.push(("변경 사유".to_owned(), "—".to_owned(), reason.to_owned()));
    }
    result
}
