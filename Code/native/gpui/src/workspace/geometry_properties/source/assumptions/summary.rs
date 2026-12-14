//! @brief 생성 당시의 기록에서 확인이 필요한 범위를 표를 접은 상태에서도 구분한다.

use super::Value;

/// @brief 자료에 없는 목록은 빈 배열과 다르며 어느 쪽도 검증 통과를 뜻하지 않는다.
pub(super) fn review_counts(evidence: &Value) -> String
{
    let count = |key: &str| match evidence[key].as_array()
    {
        Some(entries) => format!("{}건", entries.len()),
        None => "기록 미제공".to_owned(),
    };
    format!("원문 불일치 {} · 생략 {} · 미정 {}", count("source_conflicts"), count("omitted"), count("unknown"))
}
