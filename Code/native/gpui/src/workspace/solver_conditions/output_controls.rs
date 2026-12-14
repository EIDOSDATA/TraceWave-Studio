//! @brief 해석 기록 편집기에서 같은 선택 모양과 입력 복귀 방식을 사용한다.

use super::FocusTarget;
use crate::note::Note;
use gpui::{Div, Entity, Role, Stateful, div, prelude::*, px, rgb};

/// @brief 선택 상태를 배경색 외에도 채운 원으로 구별하고 접근성 이름에는 기호를 붙이지 않는다.
pub(super) fn choice(id: &'static str, title: &'static str, order: isize, selected: bool) -> gpui::Stateful<Div>
{
    let marker = if selected { "●" } else { "○" };
    crate::workspace::named_control_frame(id, title, order).role(Role::RadioButton)
        .aria_selected(selected).when(selected, |button| button.bg(rgb(0xdceaf8)))
        .child(format!("{marker} {title}"))
}

/// @brief 오류 안내를 포함한 입력 행을 한 단위로 배치하고 초점이 오면 모두 보이게 한다.
pub(super) fn input(
    group: &'static str, index: usize, input: &Entity<Note>, focus: &FocusTarget, notice: Option<Stateful<Div>>,
) -> Div
{
    let content = div().id((group, index)).flex().flex_col().gap_1().child(input.clone()).children(notice);
    focus.track_input(content).flex_1().min_w(px(210.))
}
