//! @brief 사본에 보존된 채택 당시의 변경과 연구 출처를 현재 설계의 상태와 구분한다.

use serde_json::Value;

/// @brief 사본에서 확인 가능한 등록 정보만 알리고 과거 채택값을 현재 편집값으로 표현하지 않는다.
pub(super) fn summary(data: &Value) -> &'static str
{
    if data["receipt"]["revision"] == data["head"] && data["head"] == data["saved"]
    {
        "후보 채택 확인 · 이 사본에 저장한 개정입니다. 원본의 현재 상태는 확인하지 않았습니다."
    }
    else
    {
        "후보 채택 확인 · 과거 채택 기록입니다. 사본의 현재 개정과 저장 개정을 확인하세요."
    }
}

/// @brief 선택한 후보와 그 후보가 재사용한 계산의 번호는 각각 1부터 표시한다.
pub(super) fn candidate(item: &Value) -> String
{
    let number = |key: &str| item[key].as_u64().and_then(|index| index.checked_add(1));
    let Some(selected) = number("index") else
    {
        return "후보 번호 미기록".to_owned();
    };
    match number("calculated_ordinal")
    {
        Some(actual) if actual == selected => format!("후보 {selected}"),
        Some(actual) => format!("후보 {selected} · 후보 {actual}의 계산 재사용"),
        None => format!("후보 {selected} · 계산 순번 미기록"),
    }
}

/// @brief 채택 전후 수치와 단위를 한 줄씩 묶고 사용자가 정한 이름을 유지한다.
pub(super) fn values(item: &Value) -> String
{
    item["values"].as_array().into_iter().flatten().map(|row|
    {
        format!("{} · {} → {}", super::text(&row["label"]), super::text(&row["before_display"]),
            super::text(&row["after_display"]))
    }).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 이전 후보의 계산을 재사용해도 선택 번호와 과거 채택의 의미를 바꾸지 않는다.
    #[test]
    fn display_preserves_selected_candidate_and_history()
    {
        let mut data = json!({"head": "a", "saved": "a", "receipt": {
            "revision": "a", "index": 2,
            "values": [{"label":"폭", "before_display":"7 mm", "after_display":"6 mm"}]
        }});
        assert!(summary(&data).contains("저장한 개정"));
        assert_eq!(candidate(&data["receipt"]), "후보 3 · 계산 순번 미기록");
        assert_eq!(values(&data["receipt"]), "폭 · 7 mm → 6 mm");
        data["head"] = json!("b");
        data["receipt"]["calculated_ordinal"] = json!(0);
        assert!(summary(&data).contains("과거 채택"));
        assert_eq!(candidate(&data["receipt"]), "후보 3 · 후보 1의 계산 재사용");
    }
}
