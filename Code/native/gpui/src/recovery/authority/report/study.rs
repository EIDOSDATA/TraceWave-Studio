//! @brief 연구 등록과 실행 제어를 구분하고 접수 당시 응답과 마지막 상태를 함께 읽는다.

use super::{Value, text};
use crate::workspace::study_state_label;

type Row = (&'static str, &'static str, String);

/// @brief 과거 접수가 현재 실행이나 수렴 판정을 대신하지 않도록 안내한다.
pub(super) fn summary(receipt: &Value) -> &'static str
{
    match receipt["action"].as_str()
    {
        Some("create") if receipt["active"] == true =>
        {
            "연구 등록 확인 · 진행 중인 연구입니다. 다시 실행하지 마세요."
        }
        Some("create") if receipt["state"] == "ready" =>
        {
            "연구 등록 확인 · 실행 전입니다. 시작 여부는 시작 요청 키로 확인하세요."
        }
        Some("create") => "연구 등록 확인 · 마지막 실행 상태와 결과 판정은 별개입니다.",
        Some("cancel") if receipt["response_state"] == "completed" =>
        {
            "연구 취소 요청 확인 · 요청 당시 이미 완료된 연구입니다."
        }
        Some("cancel") => "연구 취소 요청 확인 · 취소 여부는 마지막 연구 상태에서 확인하세요.",
        _ if receipt["active"] == true => "연구 제어 접수 확인 · 진행 중인 연구입니다. 다시 실행하지 마세요.",
        _ => "연구 제어 접수 확인 · 당시 응답과 마지막 연구 상태를 구분해 표시합니다.",
    }
}

/// @brief 긴 식별자와 해시를 읽기 전에 연구 이름, 요청 동작과 두 시점의 상태를 확인한다.
pub(super) fn overview(item: &Value) -> [Row; 5]
{
    let kind = match item["study_type"].as_str()
    {
        Some("adaptive") => "전계 적응 연구",
        Some("grid") => "격자 연구",
        Some("sweep") => "설계 스윕",
        _ => "미기록",
    };
    let action = match item["action"].as_str()
    {
        Some("create") => "등록",
        Some("start") => "시작",
        Some("resume") => "재개",
        Some("cancel") => "취소",
        _ => "미기록",
    };
    [
        ("edit-authority-study-name", "연구 이름", text(&item["name"])),
        ("edit-authority-study-kind", "연구 종류", kind.to_owned()),
        ("edit-authority-study-action", "조회한 요청", action.to_owned()),
        ("edit-authority-study-response", "접수 당시 응답", study_state_label(&item["response_state"]).to_owned()),
        ("edit-authority-study-state", "마지막 연구 상태", study_state_label(&item["state"]).to_owned()),
    ]
}

/// @brief 등록 근거를 연구별로 구분하고 수렴·품질 판정은 해당 보고서에 남긴다.
pub(super) fn evidence(item: &Value) -> Vec<Row>
{
    let mut rows = vec![
        ("edit-authority-study-count", "실행 제어 영수증", format!("{}건", item["controls"])),
        ("edit-authority-study-snapshot", "기준 스냅샷 ID", text(&item["snapshot"])),
    ];
    if let Some(reused) = item["baseline_reused"].as_bool()
    {
        let title = if reused { "완료 실행 재사용" } else { "새 기준 실행" };
        rows.push(("edit-authority-study-baseline", "기준 전계", title.to_owned()));
    }
    if let Some(hash) = item["review_hash"].as_str()
    {
        rows.push(("edit-authority-study-review", "스윕 검토 해시", hash.to_owned()));
    }
    rows.push(("edit-authority-study-canonical", "연구 기준 정규 SHA-256", text(&item["canonical"])));
    rows.push(("edit-authority-study-definition", "연구 정의 SHA-256", text(&item["definition_sha"])));
    rows
}

#[cfg(test)]
mod tests;
