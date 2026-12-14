//! @brief 고정 자료의 표본 순번과 출처를 실시간 비교와 보고서에서 같은 방식으로 읽는다.

use serde_json::Value;

/// @brief 생성한 자료와 계측 원문을 구별하고 알 수 없는 출처를 측정으로 간주하지 않는다.
fn origin(value: &Value) -> &str
{
    match value.as_str()
    {
        Some("interpolated") => "보간",
        Some("derived") => "파생",
        Some("missing") => "미기록",
        None => "출처 미정",
        Some("computed") | Some("calculated") => "계산",
        Some("imported") => "가져온 표본",
        Some("measured") => "측정",
        Some("native") | Some("exact") | Some("original") => "원래 표본",
        Some(value) => value,
    }
}

/// @brief 비교 대상마다 주파수 격자가 다르므로 각 자료 자체의 절대 순번을 한 번만 변환한다.
pub(in crate::result_view) fn origins(row: &Value) -> [String; 2]
{
    let label = |side: &str, index: &str|
    {
        let value = &row["sample_origins"][side];
        match row[index].as_u64().and_then(|number| number.checked_add(1))
        {
            Some(number) => format!("{number}번 {}", origin(value)),
            None if row.get(index).is_some_and(Value::is_null) => "주파수 부재".to_owned(),
            None => origin(value).to_owned(),
        }
    };
    [format!("A {}", label("left", "left_index")), format!("B {}", label("right", "right_index"))]
}

/// @brief 제품 문구만 다듬고 저장 보고서와 공개 비교 응답의 원문은 보존한다.
pub(in crate::result_view) fn reason(row: &Value) -> String
{
    row["reason"].as_str().unwrap_or("사유 미기록").replace("시간/위상 규약", "시간·위상 규약")
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 값이 없는 현상, 대응 주파수가 없는 현상, 출처가 없는 과거 자료는 각각 다르다.
    #[test]
    fn absent_frequency_is_not_missing_origin()
    {
        let row = json!({"left_index":8,"right_index":null,"sample_origins":{"left":"missing","right":null}});
        assert_eq!(origins(&row).join(" · "), "A 9번 미기록 · B 주파수 부재");
        let row = json!({"left_index":80,"right_index":5});
        assert_eq!(origins(&row).join(" · "), "A 81번 출처 미정 · B 6번 출처 미정");
        let row = json!({"sample_origins":{"left":"derived","right":"measured"}});
        assert_eq!(origins(&row).join(" · "), "A 파생 · B 측정");
    }

    /// @brief 기준 임피던스가 다른 공통 주파수도 두 순번과 출처를 갖는다.
    #[test]
    fn incompatible_reference_still_has_two_samples()
    {
        let row = json!({"left_index":2,"right_index":1,"difference_ri":null,
            "sample_origins":{"left":"derived","right":"imported"}});
        assert_eq!(origins(&row).join(" · "), "A 3번 파생 · B 2번 가져온 표본");
    }
}
