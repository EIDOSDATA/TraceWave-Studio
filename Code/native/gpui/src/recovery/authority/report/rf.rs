//! @brief RF 검증의 요청별 응답과 마지막 실행 상태를 구분하고 등록 당시 비교 한계를 표시한다.

use super::{Value, text};

mod evidence;

#[cfg(test)]
mod tests;

pub(super) use evidence::history;

type Row = (&'static str, &'static str, String);

/// @brief 실행 종료나 판정 보고서가 실측 정확도 또는 격자 수렴의 합격으로 읽히지 않게 한다.
pub(super) fn summary(item: &Value) -> &'static str
{
    match item["state"].as_str()
    {
        Some("cancel_requested") => "RF 검증 취소 요청 확인 · 아직 종료되지 않은 단계가 있습니다.",
        Some("cancelled") => "RF 검증 취소 확인 · 취소 전 실행과 별도 판정 기록을 함께 표시합니다.",
        Some("running") => "RF 검증 실행 중 · 단계별 작업은 작업 ID로 확인하세요.",
        Some("recorded") => "RF 검증 보고서 확인 · 격자 수렴과 실측 정확도는 미확립입니다.",
        _ => "RF 검증 계획 확인 · 각 단계의 실행과 판정 보고서는 별도 기록입니다.",
    }
}

/// @brief 등록 이후에 취소 또는 평가해도 원래 키의 응답은 바뀌지 않는다.
fn response(item: &Value) -> String
{
    let reply = &item["response"];
    match (item["action"].as_str(), reply["status"].as_str())
    {
        (Some("create"), _) if reply["state"] == "plan" => "캠페인 생성 · 계획 등록".to_owned(),
        (Some("cancel"), Some("cancel_requested")) => "취소 요청 · 종료 대기".to_owned(),
        (Some("cancel"), Some("cancelled")) => "취소 요청 · 취소 완료".to_owned(),
        (Some("assess"), Some("partial_evidence")) =>
        {
            let selected = reports(item).iter().enumerate().find(|(_, row)| row["report_id"] == reply["report_id"]);
            selected.map_or_else(|| "판정 번호 미확인".to_owned(),
                |(index, report)| format!("판정 {} · 부분 근거 기록 · 독립 비교 {}", index + 1, reference(report)))
        }
        _ => "미기록".to_owned(),
    }
}

/// @brief 보고서는 생성 순서를 유지해 이전 판정을 마지막 판정으로 덮어쓰지 않는다.
fn reports(item: &Value) -> &[Value]
{
    item["reports"].as_array().map_or(&[], Vec::as_slice)
}

/// @brief 어떤 판정에서 비교한 값인지 명시하고 미확립과 미평가를 나눈다.
fn reference(report: &Value) -> &'static str
{
    match report["independent_reference"].as_str()
    {
        Some("within_preliminary_reference") => "초도 기준 이내",
        Some("requires_review") => "재검토 필요",
        Some("not_established") => "미평가",
        _ => "미기록",
    }
}

/// @brief 요청을 구분하는 응답과 마지막 기록, 비교 범위를 긴 식별자보다 먼저 배치한다.
pub(super) fn overview(item: &Value) -> Vec<Row>
{
    let state = match item["state"].as_str()
    {
        Some("plan") => "계획 등록",
        Some("recorded") => "판정 기록 있음",
        Some("running") => "실행 중",
        Some("cancel_requested") => "취소 요청 · 종료 대기",
        Some("cancelled") => "취소 완료",
        _ => "미기록",
    };
    let jobs = item["jobs"].as_array().map_or(0, Vec::len);
    let count = reports(item).len();
    let mut rows = vec![
        ("edit-authority-rf-name", "RF 캠페인", text(&item["name"])),
        ("edit-authority-rf-response", "접수 당시 응답", response(item)),
        ("edit-authority-rf-state", "마지막 상태", format!("{state} · 단계 작업 {jobs}건 · 판정 {count}건")),
    ];
    if let Some(last) = reports(item).last()
    {
        rows.push(("edit-authority-rf-latest", "최근 독립 비교", format!("판정 {count} · {}", reference(last))));
    }
    rows.push(("edit-authority-rf-scope", "검증 범위",
        format!("계획 {}건 · 실행 전 차단 {}건 · 실측 미확립", item["case_count"], item["blocked_count"])));
    if let Some(id) = item["response"]["report_id"].as_str()
    {
        rows.push(("edit-authority-rf-reply-id", "응답 보고서 ID", id.to_owned()));
        rows.push(("edit-authority-rf-reply-sha", "응답 판정 해시", text(&item["response"]["assessment_hash"])));
    }
    rows
}

/// @brief 현행 기본값 대신 등록 당시 한계의 수와 단위를 유지한다.
fn number(value: &Value) -> String
{
    value.as_number().map_or_else(|| "미정".to_owned(), ToString::to_string)
}

/// @brief 고정된 격자 비교의 범위와 독립 모델의 허용 오차를 구분한다.
pub(super) fn criteria(item: &Value) -> Vec<Row>
{
    let criteria = &item["criteria"];
    let limits = &criteria["dipole"];
    vec![
        ("edit-authority-input", "등록 기준 개정", text(&item["input"])),
        ("edit-authority-rf-reference", "반파장 기준 지향성", format!("{} · 선형값", number(&criteria["reference_directivity"]))),
        ("edit-authority-rf-limits", "초도 오차 한계", format!("패턴 최대 {} · 지향성 상대 {} · 효율 절대 {}",
            number(&limits["maximum_pattern_error"]), number(&limits["relative_directivity_error"]),
            number(&limits["efficiency_error"]))),
        ("edit-authority-rf-mesh", "격자 상대 변화 한계", number(&criteria["mesh_relative_change_acceptance"])),
        ("edit-authority-rf-count", "캠페인 영수증", format!("{}건 · 개별 단계 작업 제외", item["controls"])),
        ("edit-authority-rf-snapshot", "스냅샷 ID", text(&item["snapshot"])),
        ("edit-authority-rf-sha", "등록 원본 정규 해시", text(&item["canonical"])),
        ("edit-authority-rf-review", "검토 해시", text(&item["review_hash"])),
        ("edit-authority-rf-plan", "계획 원문 SHA-256", text(&item["definition_sha"])),
    ]
}
