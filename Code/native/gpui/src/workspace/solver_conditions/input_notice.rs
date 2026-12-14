//! @brief 해석 조건 편집기의 진단을 같은 모양과 접근성 역할로 표시한다.

use gpui::{Div, Role, Stateful, div, prelude::*, rgb};

/// @brief 입력 옆에는 수정 방법을 쓰고 원래 오류 경로는 접근성 정보와 도움말에 보존한다.
pub(super) fn notice(id: &'static str, title: &'static str, error: &str, message: String) -> Stateful<Div>
{
    let label = div().id(id).accessibility_id(id)
        .role(Role::Alert).aria_label(error.to_owned()).w_full().min_w_0().p_2().text_sm()
        .border_l_2().border_color(rgb(0x91251e)).text_color(rgb(0x91251e)).bg(rgb(0xffefed))
        .child(message);
    crate::tool_icons::hint(label, title, error, None)
}
