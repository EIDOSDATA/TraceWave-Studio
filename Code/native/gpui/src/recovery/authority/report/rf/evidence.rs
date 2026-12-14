//! @brief 캠페인의 각 판정과 단계 작업을 접근성 도구로 구별할 수 있는 행으로 구성한다.

use super::{Value, reference, reports, text};
use super::super::job_state_label;
use gpui::SharedString;

/// @brief 단계 작업은 판정 보고서와 별도 ID를 가지며 작업 자체의 종료 상태만 가리킨다.
fn phase(job: &Value) -> &'static str
{
    match job["phase"].as_str()
    {
        Some("plan") => "계획",
        Some("prepare") => "준비",
        Some("solve") => "해석",
        Some("postprocess") => "재후처리",
        _ => "단계 미기록",
    }
}

/// @brief 격자의 관찰값이 있어도 수렴 판정으로 표시하지 않는다.
fn scope(report: &Value) -> String
{
    let mesh = match report["mesh"].as_str()
    {
        Some("observed_not_established") => "격자 변화 관찰",
        Some("not_established") => "격자 미평가",
        _ => "격자 미기록",
    };
    let measurement = if report["measurement"] == "unknown" { "실측 미확립" } else { "실측 미기록" };
    format!("독립 비교 {} · {mesh} · {measurement}", reference(report))
}

/// @brief 판정마다 별도의 근거와 원문 해시를 두고 각 작업에 사례와 단계를 함께 표시한다.
pub(in super::super) fn history(item: &Value) -> Vec<(SharedString, SharedString, String)>
{
    let mut rows = Vec::new();
    for (index, report) in reports(item).iter().enumerate()
    {
        for (field, title, value) in [
            ("scope", "범위", scope(report)),
            ("id", "보고서 ID", text(&report["report_id"])),
            ("sha", "판정 해시", text(&report["assessment_hash"])),
        ]
        {
            let id = format!("edit-authority-rf-report-{field}-{index}");
            rows.push((id.into(), format!("판정 {} · {title}", index + 1).into(), value));
        }
    }
    for (index, job) in item["jobs"].as_array().into_iter().flatten().enumerate()
    {
        let id = format!("edit-authority-rf-job-{index}");
        let title = format!("{} · {}", text(&job["case_id"]), phase(job));
        let state = job_state_label(job["state"].as_str());
        rows.push((id.into(), title.into(), format!("{state} · {}", text(&job["job_id"]))));
    }
    rows
}
