//! @brief 최종 등록 후보의 출처를 읽고 미정 조건을 임의의 기준값으로 대체하지 않는다.

use super::{Value, array};

/// @brief 값이 없거나 비어 있을 때만 미정으로 표시한다.
pub(super) fn text(value: &Value) -> &str
{
    value.as_str().filter(|text| !text.trim().is_empty()).unwrap_or("미정")
}

/// @brief 합성 검증 자료와 사용자 제출 측정의 구분을 실측 검증 결과와 분리한다.
pub(super) fn classification(record: &Value) -> &'static str
{
    match record["data_class"].as_str()
    {
        Some("synthetic_fixture") => "합성 검증 자료",
        Some("measurement") => "사용자 제출 측정",
        _ => "분류 미정",
    }
}

/// @brief 부분 미리보기의 길이와 무관하게 등록 후보의 전체 주파수 범위를 읽는다.
pub(super) fn range(descriptor: &Value) -> String
{
    let samples = descriptor["sample_count"].as_u64().map_or_else(
        || "표본 수 미정".to_owned(), |count| format!("{count}개"));
    let frequency = descriptor["frequency_min_hz"].as_f64().zip(descriptor["frequency_max_hz"].as_f64())
        .map_or_else(|| "주파수 미정".to_owned(), |(low, high)| format!("{low}–{high} Hz"));
    format!("{frequency} · {samples}")
}

/// @brief 입력부터 표시하고 반사 채널은 한 번만 읽는다. 나머지 축은 전체 표에 남긴다.
pub(super) fn port_summary(
    descriptor: &Value, [output, input]: [usize; 2], feed: impl Fn(usize) -> Option<String>,
) -> String
{
    let reference = if descriptor["z0_frequency_dependent"] == true { "첫 주파수 Z0" } else { "Z0" };
    let port = |index: usize|
    {
        let value = super::super::impedance(&descriptor["z0_ohm"][index]);
        let linked = feed(index).unwrap_or_else(|| "미지정".to_owned());
        format!("파일 P{} · {reference} {value} → 급전 {linked}", index + 1)
    };
    if input == output
    {
        port(input)
    }
    else
    {
        format!("{}  /  {}", port(input), port(output))
    }
}

/// @brief 입력 포트는 열, 출력 포트는 행으로 찾아 파일 순서가 바뀐 열 대응도 복원한다.
pub(super) fn pair(mapping: &Value, [output, input]: [usize; 2]) -> String
{
    let selected = array(&mapping["pairs"]).iter().find(|pair|
    {
        pair["row"].as_u64() == Some(output as u64) && pair["column"].as_u64() == Some(input as u64)
    });
    let Some((first, second)) = selected.and_then(|item|
    {
        item["first_column"].as_u64().zip(item["second_column"].as_u64())
    })
    else
    {
        return "대응 미정".to_owned();
    };
    match mapping["complex_format"].as_str()
    {
        Some("RI") => format!("실수 열 {first} · 허수 열 {second}"),
        Some("MA") => format!("크기 열 {first} · 위상 열 {second}"),
        Some("DB") => format!("dB 열 {first} · 위상 열 {second}"),
        _ => format!("첫 열 {first} · 둘째 열 {second}"),
    }
}

/// @brief 파일 검토와 기록 검토가 같은 원문, 전체 포트 순서와 자료 조건을 사용하는지 대조한다.
pub(in crate::result_view::import) fn matches_source(review: &Value, digest: &str, candidate: &Value) -> bool
{
    let anchor = &candidate["record"]["data_anchor"];
    candidate["dataset_id"].is_string()
        && candidate["dataset_id"] == anchor["dataset_id"]
        && candidate["dataset_id"] == review["record_id"]
        && anchor["raw"]["sha256"].as_str() == Some(digest)
        && review["descriptor"].is_object()
        && candidate["descriptor"] == review["descriptor"]
}
