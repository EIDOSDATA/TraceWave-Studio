//! @brief 오른쪽 보고서 근거에 현재 개정과 당시의 기준 사례 및 판정 출처를 구분한다.

use super::{Project, Selection, StudyView, array, historical, identity, metric, section_title, status, study_state};
use gpui::{Div, Role, Stateful, div, prelude::*, rgb};
use serde_json::Value;
use uuid::Uuid;

impl StudyView
{
    /// @brief 선택한 연구가 없거나 읽기 오류가 나면 이전 판정 근거를 재사용하지 않는다.
    pub(in crate::result_view) fn properties(&self, project: &Project) -> Div
    {
        if self.selected == Some(Selection::Historical)
        {
            return historical::properties();
        }
        let panel = div().min_w_0().w_full();
        let report = &self.report;
        if !report.is_object()
        {
            let hint = if self.error.is_some()
            {
                "원본 검사가 끝나지 않아 판정 근거를 표시할 수 없습니다."
            }
            else
            {
                "격자 연구나 보존 보고서를 선택하면 원본 근거가 표시됩니다."
            };
            return panel.child(report_evidence().child(status("study-evidence-empty", hint.to_owned())));
        }
        let revision = report["snapshot"]["revision_id"].as_str().unwrap_or("미기록");
        let snapshot = report["snapshot"]["snapshot_id"].as_str().unwrap_or("미기록");
        let relation = relation(report, project.head());
        let id = report["study_id"].as_str().unwrap_or("미기록");
        panel.child(report_evidence()
            .child(status("study-status", format!("{} · 읽기 전용", study_state(&report["state"]))))
            .child(status("study-source-id", format!("원본 연구 {id}")))
            .child(status("study-revision", format!("입력 개정 {revision} · {relation}")))
            .child(status("study-snapshot", format!("입력 스냅샷 {snapshot}")))
            .child(status("study-reference", reference(report)))
            .when_some(report["assessment_artifact"]["sha256"].as_str(), |panel, digest|
            {
                panel.child(status("study-report-digest", format!("판정 파일 SHA-256 {digest}")))
            })
            .child(status("study-validation", "독립 물리 검증 미확립 · 제작 미검증 · 실측 미검증".to_owned())))
    }
}

/// @brief 보고서를 연 뒤 설계가 바뀌어도 현재 입력과의 관계만 새로 확인한다.
pub(super) fn relation(report: &Value, head: Uuid) -> &'static str
{
    match identity(&report["snapshot"]["revision_id"])
    {
        Some(id) if id == head => "현재 설계",
        Some(_) => "과거 설계",
        None => "개정 관계 미기록",
    }
}

/// @brief 방사 수지는 실제로 게시한 마지막 완료 사례에만 연결한다.
pub(super) fn reference(report: &Value) -> String
{
    let saved = &report["assessment"];
    let adaptive = &report["specification"]["field_adaptive"];
    if adaptive.is_object()
    {
        let origin = match adaptive["baseline_reused"].as_bool()
        {
            Some(true) => "완료 실행 재사용",
            Some(false) => "별도 기준 실행",
            None => "재사용 여부 미기록",
        };
        return format!("전계 세분화 기준 · {origin}");
    }
    if !saved["reference_radiation_budget"].is_object()
    {
        return "기준 방사 수지 미게시".to_owned();
    }
    let cases = array(&report["cases"]);
    if let Some(case) = cases.last()
        && case["phase"] == "done" && identity(&case["result_id"]).is_some()
        && array(&saved["case_result_ids"]).last() == Some(&case["result_id"])
    {
        return format!("방사 수지 기준 · 수준 {} · {}", cases.len(), metric(&case["grid_mm"], " mm"));
    }
    "기준 실행 확인 필요".to_owned()
}

/// @brief 현재 프로젝트와 보존 보고서에서 근거 영역의 접근성 이름을 유지한다.
pub(super) fn report_evidence() -> Stateful<Div>
{
    div().id("study-report-evidence").accessibility_id("study-report-evidence").role(Role::Group)
        .aria_label("수렴 연구 보고서 근거").w_full().min_w_0().flex().flex_col().gap_2().p_3()
        .bg(rgb(0xffffff)).text_sm().text_color(rgb(0x20344c))
        .child(section_title("보고서 근거").text_sm())
}
