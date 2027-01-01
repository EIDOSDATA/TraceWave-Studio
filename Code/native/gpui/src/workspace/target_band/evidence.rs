//! @brief 선택한 목표의 저장 원문과 현재 적용 이력을 분리하고 당시 해석 입력을 대조한다.

use super::{
    BandEdit, FREQUENCIES, TargetBandView, TargetSection, Uuid, Workspace, control, field, label,
    named_control, navigation_control, rows, section_title, source_status, text, uuid,
};
use crate::result_view::table_with_spans;
use crate::workspace::FocusTarget;
use gpui::{Context, Div, Pixels, Role, Window, div, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, Project, Result};

mod compare;
mod focus;
mod layout;
mod records;
mod results;
mod sample_diff;
mod samples;
mod sources;
mod values;

#[cfg(test)]
mod tests;

/// @brief 저장 개정의 출처와 현재 적용된 마지막 명령은 서로 다른 시점일 수 있다.
pub(super) struct Evidence
{
    generation: Uuid,
    target: Uuid,
    saved: Uuid,
    head: Uuid,
    report: Result<Value>,
    change: usize,
    sample_page: usize,
    pair: Result<Vec<compare::Difference>>,
    result: results::Selection,
    focus: focus::Controls,
}

impl TargetBandView
{
    /// @brief 적용·저장·선택 전환 직후에만 출처와 이력을 다시 읽고 일반 그리기에서는 디스크에 접근하지 않는다.
    pub(in crate::workspace) fn prepare_evidence(
        &mut self, project: &Project, window: &mut Window, cx: &mut Context<Workspace>,
    )
    {
        if self.section != TargetSection::History || self.has_draft() || self.connections.is_some()
            || self.manufacturing.is_some()
        {
            return;
        }
        let (Some(target), Ok(band)) = (self.selected(), &self.report) else
        {
            self.evidence = None;
            return;
        };
        let head = project.head();
        let saved = project.saved_revision();
        if self.evidence.as_ref().is_some_and(|view| view.target == target && view.saved == saved && view.head == head)
        {
            return;
        }
        let report = project.desktop_target_evidence(self.revision, target).and_then(|value|
        {
            if !records::matches_target(&value, target, saved, head)
            {
                return Err(Error::Integrity("선택한 목표와 출처의 저장 개정 또는 이력의 대상이 다릅니다."));
            }
            Ok(value)
        });
        let pair = match &report
        {
            Ok(value) => compare::read(project, value, target, 0),
            Err(_) => Ok(Vec::new()),
        };
        let fields = &band["selection"]["fields"];
        let focus = focus::Controls::new(rows(&band["items"]).len(), sources::links(fields).len(), window, cx);
        let generation = Uuid::new_v4();
        if pair.as_ref().is_ok_and(|changes| changes.iter().any(|change| change.sample))
            && let Some(index) = rows(&band["items"]).iter().position(|item| uuid(&item["id"]) == Some(target))
        {
            // 저장 직후와 새로 연 이력에서 한 번만 적용한다. 이미 다른 목표·개정으로 이동하면 따라가지 않는다.
            cx.on_next_frame(window, move |workspace, window, cx|
            {
                if let Some(view) = workspace.target_band.as_ref().and_then(|band| band.evidence.as_ref())
                    && view.generation == generation && view.head == workspace.project.head()
                    && view.saved == workspace.project.saved_revision()
                    && view.focus.targets[index].handle().is_rendered(window)
                {
                    view.focus.targets[index].focus_after_layout(&workspace.scroll, window, cx);
                    cx.notify();
                }
            });
        }
        self.evidence = Some(Evidence
        {
            generation, target, saved, head, report, pair, change: 0, sample_page: 0, focus,
            result: results::Selection::open(project, target, saved),
        });
    }

    /// @brief 넓은 작업대는 왼쪽에 목표 목록, 중앙에 표, 오른쪽에 이전 결과를 배치한다.
    pub(super) fn render_evidence(&self, band: &Value, width: Pixels, cx: &mut Context<Workspace>) -> impl IntoElement
    {
        // 같은 목표와 개정으로 복귀해도 이전 단추가 새 이력의 접근성 노드와 연결되지 않게 한다.
        let generation = self.evidence.as_ref().map_or(Uuid::nil(), |view| view.generation);
        let panel = div().id(format!("target-history-{generation}")).w_full().min_w_0().flex().flex_col().gap_2().text_sm()
            .child(label("target-history-policy", "목표 변경은 과거 해석의 입력 개정과 기존 판정을 바꾸지 않습니다.".to_owned()));
        let Some(view) = &self.evidence else
        {
            return panel.child(label("target-history-no-selection", "저장한 목표를 선택하십시오.".to_owned()));
        };
        let fields = &band["selection"]["fields"];
        let (targets, active) = self.choices(view, band, cx);
        let center = match &view.report
        {
            Err(error) => div().child(alert("target-history-error", error)),
            Ok(report) => view.summary(report, fields)
                .child(self.source_panel(view, fields, cx))
                .child(view.history(report, active, cx)),
        };
        let horizontal = width >= px(860.);
        let triple = width >= px(1350.);
        let results = view.results(cx);
        let main = div().min_w_0().flex().flex_col().gap_2()
            .when(horizontal, |panel| panel.flex_1())
            .child(center);
        let layout = div().flex().w_full().min_w_0().gap_3()
            .when(!horizontal, |panel| panel.flex_col())
            .child(targets.when(horizontal, |list| list.w(px(222.)).flex_none()))
            .child(main);
        if triple
        {
            panel.child(layout.child(results.w(px(350.)).flex_none()))
        }
        else
        {
            panel.child(layout).child(results)
        }
    }
}

/// @brief 한쪽 자료가 없거나 원문 검증이 실패한 경우 다른 값으로 채우지 않는다.
fn alert(id: &'static str, error: &Error) -> gpui::Stateful<Div>
{
    let message = error.to_string();
    div().id(id).accessibility_id(id).role(Role::Alert).aria_label(message.clone())
        .bg(rgb(0xfff2e8)).text_color(rgb(0x8f381b)).p_2().child(message)
}
