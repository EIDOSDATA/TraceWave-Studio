//! @brief 메시 검토의 급전 순서를 해당 검사에서 계산한 실제 구간에 연결한다.

use super::{ConditionsView, Context, Div, MeshPreview, Pane, ReviewPage, Window, Workspace, label, rows, uuid};
use super::super::Section;
use crate::workspace::{FocusTarget, named_control_frame};
use gpui::{AccessibleAction, FontWeight, div, prelude::*, px, rgb};
use uuid::Uuid;

#[cfg(test)]
mod tests;

/// @brief 같은 조건으로 재검사하더라도 이전 요청에서 생성한 단추는 사용할 수 없다.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Source
{
    revision: Uuid,
    condition: Uuid,
    request: Uuid,
}

impl Source
{
    /// @brief 현재 저장 조건의 완성된 격자와 지원 모델이 함께 있는 경우에만 이동할 수 있다.
    fn read(revision: Uuid, selected: Uuid, preview: &MeshPreview) -> Option<Self>
    {
        let MeshPreview::Ready { request, condition, report, .. } = preview else
        {
            return None;
        };
        if selected != *condition || uuid(&report["revision_id"]) != Some(revision)
            || !report["model"].is_object() || !report["desktop_scope"].is_object()
            || !report["mesh"]["interval_report"]["intervals"].is_array()
            || !rows(&report["blocking_diagnostics"]).is_empty()
        {
            return None;
        }
        Some(Self { revision, condition: selected, request: *request })
    }
}

impl ConditionsView
{
    /// @brief 열린 편집기나 저장 대기 중인 조건을 이동 명령으로 덮지 않는다.
    pub(super) fn gap_source(&self) -> Option<Source>
    {
        if self.review.page != ReviewPage::Mesh || self.error.is_some() || self.creation.is_open()
            || self.editing_conditions() || self.pending.is_some()
        {
            return None;
        }
        Source::read(self.revision()?, self.selected?, self.preview.as_ref()?)
    }
}

/// @brief 접근성 식별자에는 급전 순번을 유지하고 계산 구간의 실제 위치는 명령에 별도로 담는다.
pub(super) fn button(source: Option<Source>, focus: Option<&FocusTarget>, number: usize, index: usize,
    name: &str, metrics: String, cx: &mut Context<Workspace>) -> Div
{
    let id = format!("solver-review-feed-gap-{number}");
    let title = format!("급전 {} 간극 {metrics} · {name}", number + 1);
    let (Some(source), Some(focus)) = (source, focus) else
    {
        return div().child(label(id, title));
    };
    let action = cx.listener(move |view, _: &(), window, cx|
    {
        view.open_feed_gap(source, index, window, cx);
    });
    let port = if name.is_empty()
    {
        format!("급전 {}", number + 1)
    }
    else
    {
        name.to_owned()
    };
    let button = named_control_frame(id, format!("{title} 구간 보기"), 36)
        .w_full().min_w_0().flex().flex_col().text_size(px(13.)).line_height(px(19.))
        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(rgb(0x154e87)).child(format!("{port} · 급전 간극 보기")))
        .child(div().text_color(rgb(0x20344c)).child(metrics))
        .on_click(cx.listener(move |view, _, window, cx|
        {
            view.open_feed_gap(source, index, window, cx);
        }))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| action(&(), window, cx));
    div().min_w_0().child(div().id(format!("solver-gap-{}-{index}", source.request)).child(focus.track(button)))
}

impl Workspace
{
    /// @brief 같은 요청의 급전 간극을 확인한 뒤 조건 탭과 상세 표만 열고 계산을 다시 실행하지 않는다.
    fn open_feed_gap(&mut self, source: Source, index: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.pane != Pane::SolverReview || self.has_input_review()
            || self.project.head() != source.revision || self.project.saved_revision() != source.revision
        {
            return;
        }
        let Some(view) = &self.conditions else
        {
            return;
        };
        if view.gap_source() != Some(source) || !view.review.plot.handle().is_rendered(window)
            || !view.preview.as_ref().is_some_and(|preview| preview.has_feed_gap(index))
        {
            return;
        }
        self.open_solver_conditions(window, cx);
        if self.pane == Pane::Conditions && let Some(view) = &mut self.conditions
            && view.gap_source() == Some(source)
        {
            view.section = Section::Grid;
            self.select_solver_mesh_interval(source.request, index, window, cx);
        }
    }
}
