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
    let mut directions = div().min_w_0().flex().flex_wrap().gap_1();
    let mut selection = div().min_w_0().flex().flex_wrap().gap_1();
    let mut order = 192;
    for (id, axis) in views
    {
        let button = tab(id, axis.title(), order, scene.axis() == axis);
        directions = directions.child(action(binding, button, Change::Axis(axis), cx));
        order += 1;
    }
    for (id, title, change) in bodies
    {
        if matches!(change, Change::Row) && scene.selected().is_none()
        {
            continue;
        }
        selection = selection.child(action(binding, control(id, title, order), change, cx));
        order += 1;
    }
    div().flex().flex_wrap().gap_x_3().gap_y_1().child(directions).child(selection)
}

/// @brief 다른 게시 기록으로 넘어간 뒤 도착한 명령은 현재 그림에 적용하지 않는다.
fn action(binding: &Binding, button: Stateful<Div>, change: Change, cx: &mut Context<Workspace>) -> Stateful<Div>
{
    let source = binding.clone();
    command(button, cx, move |view, _, _|
    {
        if !matches_record(view, &source)
        {
            return Ok(None);
        }
        Ok(view.step.change(change))
    })
}
