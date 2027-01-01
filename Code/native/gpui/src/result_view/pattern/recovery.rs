//! @brief 방사 원본을 다시 대조하고 선택한 관측량과 시점을 복구한다.

use super::{PatternView, SERIES};
use crate::result_view::{Tab, workbench::command};
use crate::workspace::{Workspace, control};
use gpui::{Context, Div, FocusHandle, Role, div, prelude::*, rgb};
use std::rc::Rc;

impl PatternView
{
    /// @brief 조회가 실패하면 차트나 사라진 관측량 단추 대신 재시도 단추로 이동한다.
    pub(in crate::result_view) fn retry_focus(&self) -> Option<FocusHandle>
    {
        self.error.as_ref().map(|_| self.retry.handle())
    }

    /// @brief 같은 오류 화면에서 보낸 명령만 받는다. 원본이나 주파수를 바꾸면 이전 요청은 만료된다.
    pub(super) fn recovery(&self, error: &Rc<str>, cx: &mut Context<Workspace>) -> Div
    {
        let mode = if self.show_surface
        {
            "3D 패턴"
        }
        else
        {
            "2D 절단면"
        };
        let name = SERIES[self.observable].1;
        let message = format!("{mode}의 {name} 기록을 읽지 못했습니다. 원본을 확인한 뒤 다시 읽으세요. {error}");
        let failure = error.clone();
        let button = control("radiation-cut-retry", "같은 관측량 다시 읽기", 41);
        let retry = command(button, cx, move |view, project|
        {
            if view.tab != Tab::Pattern || !view.pattern.error.as_ref().is_some_and(|active| Rc::ptr_eq(active, &failure))
            {
                return None;
            }
            view.load_radiation(project);
            if let Some(focus) = view.pattern.retry_focus()
            {
                view.pattern.retry.reveal_after_layout(&view.pattern.viewport);
                return Some(focus);
            }
            view.pattern.pattern.as_ref().map(|_| view.pattern.tool_focus[0].handle())
        });
        self.retry.track_trailing_preview(div().flex().flex_col().items_start().gap_2()
            .child(div().id("radiation-cut-error").accessibility_id("radiation-cut-error")
                .role(Role::Alert).aria_label(message.clone()).p_2().w_full()
                .bg(rgb(0xffefed)).text_color(rgb(0x91251e)).child(message))
            .child(retry.track_focus(&self.retry.handle())))
    }
}
