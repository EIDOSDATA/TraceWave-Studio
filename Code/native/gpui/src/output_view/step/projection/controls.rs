//! @brief 시점과 몸체 조작을 구분해 배치하고 현재 시점을 단추와 접근성 이름에 함께 표시한다.

use super::{Axis, Binding, Change, Projection, Workspace, command, control, matches_record};
use crate::output_view::tab;
use gpui::{Context, Div, Stateful, div, prelude::*};

/// @brief 시점 전환과 몸체 조작은 각각 한 묶음으로 줄을 바꾸며 탭 순서를 유지한다.
pub(super) fn actions(binding: &Binding, scene: &Projection, cx: &mut Context<Workspace>) -> Div
{
    let views = [
        ("output-step-view-oblique", Axis::Oblique),
        ("output-step-view-top", Axis::Top),
        ("output-step-view-front", Axis::Front),
        ("output-step-view-side", Axis::Side),
    ];
    let bodies = [
        ("output-step-body-prev", "이전 몸체", Change::Body(Some(true))),
        ("output-step-body-next", "다음 몸체", Change::Body(Some(false))),
        ("output-step-body-all", "전체 몸체", Change::Body(None)),
        ("output-step-to-row", "선택 행으로", Change::Row),
        ("output-step-projection-close", "정투영 닫기", Change::Close),
    ];
    let mut directions = div().id(binding.view_controls()).min_w_0().flex().flex_wrap().gap_1();
    let mut selection = div().id(format!("step-bodies-{}", scene.selection_id()))
        .min_w_0().flex().flex_wrap().gap_1();
    let mut order = 192;
    for (id, axis) in views
    {
        let button = tab(id, axis.title(), order, scene.axis() == axis);
        directions = directions.child(action(binding, button, Change::Axis(axis), None, cx));
        order += 1;
    }
    for (id, title, change) in bodies
    {
        if matches!(change, Change::Row) && scene.selected().is_none()
        {
            continue;
        }
        selection = selection.child(action(binding, control(id, title, order), change, Some(scene.selection_id()), cx));
        order += 1;
    }
    div().flex().flex_wrap().gap_x_3().gap_y_1().child(directions).child(selection)
}

/// @brief 시점은 게시 기록에, 몸체 조작은 현재 선택에도 묶어 이전 요청을 거른다.
fn action(
    binding: &Binding, button: Stateful<Div>, change: Change, selection: Option<uuid::Uuid>,
    cx: &mut Context<Workspace>,
) -> Stateful<Div>
{
    let source = binding.clone();
    command(button, cx, move |view, _, _|
    {
        if !matches_record(view, &source)
            || selection.is_some_and(|id| view.step.scene.as_ref().map(Projection::selection_id) != Some(id))
        {
            return Ok(None);
        }
        Ok(view.step.change(change))
    })
}
