//! @brief 목록은 접수한 격자와 단계를 표시하고 상세는 선택한 작업의 봉인 출처와 대조한다.

use super::{Div, Project, Uuid, Value, div, identity, label, rgb, selection, text};
use crate::core_display;
use gpui::prelude::*;
use tracewave_core::DesktopReferenceSource;

/// @brief 명시적으로 선택하거나 새로 조회했을 때 확인한 한 작업의 출처다.
pub(super) type Verified = Result<Option<DesktopReferenceSource>, String>;

/// @brief 출처가 손상된 실행을 사용자 기판이나 다른 참조 사례로 대신 표시하지 않는다.
pub(super) fn read(project: &Project, job: Uuid) -> Verified
{
    project.desktop_reference_job(job).map_err(|error| core_display::error(&error))
}

/// @brief 한 단계의 격자와 동작을 먼저 밝혀 같은 개정의 여러 행을 구분한다.
pub(super) fn title(row: &Value) -> String
{
    let source = &row["reference"];
    let kind = match source["kind"].as_str()
    {
        Some("campaign") => "RF 검증",
        Some("standalone") => "단독 참조",
        None if source.is_null() => return text(row.get("scope").unwrap_or(&row["title"])).to_owned(),
        _ => return "참조 출처 미확인".to_owned(),
    };
    let Some(grid) = source["grid_mm"].as_f64().filter(|grid| grid.is_finite() && *grid > 0.) else
    {
        return "참조 격자 미확인".to_owned();
    };
    format!("{kind} · {}", core_display::reference_step(grid, text(&source["phase"])))
}

/// @brief 기준 개정이 같더라도 고정 다이폴에 사용자의 현재 기판이 쓰였다고 해석하지 않는다.
pub(super) fn relation(row: &Value, head: Uuid, saved: Uuid) -> &'static str
{
    if row["reference"].is_null()
    {
        return selection::revision_relation(row, head, saved);
    }
    match identity(&row["revision"])
    {
        Some(input) if input == head => "기준 개정 · 현재 편집과 동일",
        Some(input) if input == saved => "기준 개정 · 마지막 저장과 동일",
        Some(_) => "기준 개정 · 과거 입력",
        None => "기준 개정 미확인",
    }
}

/// @brief 등록 정보가 바뀌거나 다른 실행이 선택되면 재조회 전까지 원본 열기를 제공하지 않는다.
pub(super) fn check(verified: &Verified, row: &Value) -> Result<(), String>
{
    let info = &row["reference"];
    let retry = if row.get("job_id").is_some()
    {
        "같은 이벤트를 다시 선택하세요."
    }
    else
    {
        "현재 상태를 다시 조회하세요."
    };
    match verified
    {
        Ok(None) if info.is_null() => Ok(()),
        Ok(Some(origin)) if identity(row.get("job_id").unwrap_or(&row["id"])) == Some(origin.job)
            && identity(&row["run_id"]) == Some(origin.run)
            && identity(&row["revision"]) == Some(origin.revision) && info["grid_mm"].as_f64() == Some(origin.grid_mm)
            && info["phase"] == origin.phase && identity(&info["campaign"]) == origin.campaign
            && matches!((info["kind"].as_str(), origin.campaign), (Some("campaign"), Some(_)) | (Some("standalone"), None)) =>
        {
            Ok(())
        }
        Err(message) => Err(format!("작업 출처 확인 실패 · {message} · 원본을 복원한 뒤 {retry}")),
        _ => Err(format!("선택한 작업과 원래 해석의 출처가 다릅니다. {retry}")),
    }
}

/// @brief 단독 참조에는 가상의 캠페인 ID를 붙이지 않는다.
pub(super) fn properties(prefix: &str, verified: &Verified, row: &Value) -> Option<Div>
{
    let origin = verified.as_ref().ok()?.as_ref()?;
    check(verified, row).ok()?;
    Some(summary(prefix, origin))
}

/// @brief 열기와 재대조를 통과한 동일한 원본의 표기를 작업표와 이벤트에서 공유한다.
pub(super) fn summary(prefix: &str, origin: &DesktopReferenceSource) -> Div
{
    let kind = if origin.campaign.is_some()
    {
        "RF 검증"
    }
    else
    {
        "단독 참조"
    };
    let title = format!("{kind} · {}", core_display::reference_stage(origin));
    let mut sheet = div().min_w_0().flex().flex_col().gap_1()
        .child(label(format!("{prefix}-reference"), title).font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(rgb(0x1157b3)))
        .child(label(format!("{prefix}-reference-model"), "고정 PEC 다이폴 · 기판 형상 미사용".to_owned()));
    if let Some(campaign) = origin.campaign
    {
        sheet = sheet.child(label(format!("{prefix}-campaign-name"), origin.name.clone()))
            .child(label(format!("{prefix}-campaign"), format!("캠페인 {campaign}")));
    }
    sheet
}

#[cfg(test)]
mod tests;
