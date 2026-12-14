//! @brief 현재 목록의 실행과 사용자가 차트에 고정한 실행, 미선택 상태의 마지막 작업을 구별한다.

use super::{Project, Uuid, Value, array, status};
use gpui::{Div, FontWeight, div, prelude::*, rgb};
use std::collections::HashMap;
use tracewave_core::{DesktopReferenceSource, DesktopSolverAttempt};
use crate::workspace::label;
pub(super) use crate::core_display::reference_stage as stage;

mod page;
#[cfg(test)]
mod tests;

/// @brief 격자나 이름이 동일해도 등록된 캠페인과 단독 참조는 별도 실행이다.
pub(super) fn kind(origin: &DesktopReferenceSource) -> &'static str
{
    match origin.campaign
    {
        Some(_) => "RF 검증",
        None => "단독 참조",
    }
}

/// @brief 현재 설계의 일반 해석과 고정 참조 사례의 종료 및 게시 상태를 구분한다.
pub(super) fn message(origin: &DesktopReferenceSource, job: &DesktopSolverAttempt, published: bool)
    -> (String, &'static str)
{
    let (state, next) = match job.state.as_str()
    {
        _ if job.active => ("진행 중", "단계가 끝나면 등록된 결과를 확인하세요."),
        "cancelled" => ("작업 취소", "취소한 단계의 결과는 게시되지 않았습니다."),
        "failed" => ("작업 실패", "작업 기록에서 이 단계의 실패 원인을 확인하세요."),
        "interrupted" => ("작업 중단", "작업 기록에서 중단 시점과 원문을 확인하세요."),
        _ if published => ("결과 등록", "단계별 결과를 열어 독립 참조 사례의 표본을 확인하세요."),
        _ => ("단계 확인", "작업 기록과 현재 결과 목록의 범위를 확인하세요."),
    };
    (format!("{} {state}", kind(origin)), next)
}

/// @brief 단계를 선택하기 전에 참조 범위와 계산 대상을 먼저 밝힌다.
pub(super) fn attempt_card(origin: &DesktopReferenceSource) -> Div
{
    div().flex().flex_col().items_center().max_w_full().gap_1()
        .child(label("result-empty-rf", format!("{} · {}", kind(origin), stage(origin))).font_weight(FontWeight::SEMIBOLD))
        .when(origin.campaign.is_some(), |card| card.child(label("result-empty-rf-name", origin.name.clone())))
        .child(label("result-empty-rf-scope", "고정 PEC 다이폴 · 사용자 기판과 별도".to_owned()))
}

/// @brief 일반 해석은 별도 문구를 붙이지 않는다. 출처가 훼손된 검증 작업은 일반 설계로 간주하지 않는다.
#[derive(Default)]
pub(super) struct Origins
{
    rows: HashMap<Uuid, Result<DesktopReferenceSource, String>>,
    selected: Option<DesktopReferenceSource>,
    latest: Option<(Uuid, Result<DesktopReferenceSource, String>)>,
}

/// @brief 고정 검증의 소유 실행이 일치할 때만 이전 선택이나 목록의 이름을 사용한다.
fn run(source: &Value) -> Option<Uuid>
{
    if source["kind"] == "solver"
    {
        return source["artifact_id"].as_str()?.parse().ok();
    }
    None
}

impl Origins
{
    /// @brief 매 프레임 파일을 읽지 않고 페이지 갱신 시점의 실행과 최근 작업만 대조한다.
    pub(super) fn refresh(&mut self, project: &Project, page: &Value, job: Option<&DesktopSolverAttempt>)
    {
        self.rows.clear();
        for item in array(&page["items"])
        {
            if let Some(id) = run(&item["source"])
                && let Some(result) = project.desktop_reference_run(id).transpose()
            {
                self.rows.insert(id, result.map_err(|error| crate::core_display::error(&error)));
            }
        }
        self.latest = job.and_then(|job|
        {
            let result = project.desktop_reference_job(job.job).transpose()?;
            Some((job.job, result.map_err(|error| crate::core_display::error(&error))))
        });
    }

    /// @brief 직접 연 실행이 현재 목록 밖에 있을 수 있으므로 선택할 때는 원문을 다시 검증한다.
    pub(super) fn select(&mut self, project: &Project, source: &Value) -> tracewave_core::Result<()>
    {
        self.selected = None;
        if let Some(id) = run(source)
        {
            let result = project.desktop_reference_run(id);
            if let Err(error) = &result
            {
                self.rows.insert(id, Err(crate::core_display::error(error)));
            }
            self.selected = result?;
            if let Some(origin) = &self.selected
            {
                self.rows.insert(id, Ok(origin.clone()));
            }
        }
        Ok(())
    }

    /// @brief 행 순서가 뒤바뀌어도 실행 ID로 찾고, 보관한 자료에는 같은 이름의 캠페인을 대입하지 않는다.
    pub(super) fn row(&self, source: &Value) -> Option<&Result<DesktopReferenceSource, String>>
    {
        self.rows.get(&run(source)?)
    }

    /// @brief 작업 상태가 교체됐으면 이전 작업의 출처는 표시하지 않는다.
    pub(super) fn latest(&self, job: Uuid) -> Option<&Result<DesktopReferenceSource, String>>
    {
        self.latest.as_ref().filter(|(id, _)| *id == job).map(|(_, value)| value)
    }

    /// @brief 다른 쪽 목록을 열어도 오른쪽 조건과 차트는 선택한 한 실행을 가리킨다.
    pub(super) fn selected(&self, detail: &Value) -> Option<&DesktopReferenceSource>
    {
        self.selected.as_ref().filter(|origin| run(&detail["source"]) == Some(origin.run))
    }
}

/// @brief 등록 개정은 실제로 해석한 사용자 기판과 구별하고 단독 실행에는 캠페인을 붙이지 않는다.
fn revision_label(origin: &DesktopReferenceSource, current: bool) -> String
{
    let relation = if current
    {
        "현재 개정에서 등록"
    }
    else
    {
        "과거 개정에서 등록"
    };
    let scope = match origin.campaign
    {
        Some(_) => "검증",
        None => "참조",
    };
    format!("{scope} 기준 개정 {} · {relation}", origin.revision)
}

/// @brief 선택한 원래 작업과 실행을 식별하고 실제 등록된 캠페인만 표시한다.
pub(super) fn properties(origin: &DesktopReferenceSource, current: bool) -> Div
{
    div().flex().flex_col().gap_2()
        .child(status("result-rf-origin", stage(origin)).font_weight(FontWeight::SEMIBOLD))
        .child(status("result-rf-scope", format!("{} · 고정 PEC 다이폴", kind(origin))))
        .when(origin.campaign.is_some(), |panel| panel.child(status("result-rf-campaign", origin.name.clone())))
        .child(status("result-revision", revision_label(origin, current)))
        .when_some(origin.campaign, |panel, id| panel.child(status("result-rf-id", format!("캠페인 ID {id}"))))
        .child(status("result-rf-job", format!("작업 ID {}", origin.job)))
        .child(status("result-rf-run", format!("실행 ID {}", origin.run)))
}

/// @brief 긴 식별자는 속성에 두고 제목 옆에 격자와 단계만 표시해 차트 높이를 유지한다.
pub(super) fn banner(origin: &DesktopReferenceSource) -> impl IntoElement
{
    status("result-rf-banner", format!("{} · {}", kind(origin), stage(origin)))
        .px_2().py_1().bg(rgb(0xeaf3ff)).text_color(rgb(0x1157b3))
}
