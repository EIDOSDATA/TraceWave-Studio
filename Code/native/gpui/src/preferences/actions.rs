//! @brief 환경설정 초안에 연결한 명령과 고정 하단 단추의 초점을 관리한다.

use super::{DesktopDocking, DesktopPreferences, PreferencesView, SystemColors, accessibility};
use gpui::{AccessibleAction, Context, Div, FocusHandle, Role, Stateful, Window, div, prelude::*, px, rgb};
use std::rc::Rc;
use uuid::Uuid;

/// @brief 초안이 바뀌면 실행 요청만 만료시키고 키보드 초점과 순서는 유지한다.
pub(super) struct Commands
{
    generation: Uuid,
    footer: [FocusHandle; 3],
}

impl Commands
{
    /// @brief 설정 창마다 독립적인 명령과 하단 탐색 순서를 만든다.
    pub(super) fn new(cx: &mut Context<PreferencesView>) -> Self
    {
        Self
        {
            generation: Uuid::new_v4(),
            footer: std::array::from_fn(|index| cx.focus_handle().tab_index(25 + index as isize).tab_stop(true)),
        }
    }

    /// @brief 원래 값이나 탭으로 돌아온 경우에도 이전 명령은 사용할 수 없다.
    pub(super) fn invalidate(&mut self)
    {
        self.generation = Uuid::new_v4();
    }

    /// @brief 외부 자동화 ID와 별도로 현재 초안을 표시하는 요소만 식별한다.
    pub(super) fn key(&self, id: &str) -> String
    {
        format!("{id}-{}", self.generation)
    }

    /// @brief 포인터와 접근성 실행에서 초안의 수명과 기록 중 여부를 함께 확인한다.
    pub(super) fn bind(
        &self, id: &'static str, button: Stateful<Div>, cx: &mut Context<PreferencesView>,
        run: impl Fn(&mut PreferencesView, &mut Window, &mut Context<PreferencesView>) + 'static,
    ) -> Stateful<Div>
    {
        let generation = self.generation;
        let action = Rc::new(cx.listener(move |view, _: &(), window, cx|
        {
            if view.commands.generation == generation && !view.writing
            {
                run(view, window, cx);
            }
        }));
        let click = action.clone();
        button.accessibility_id(id)
            .on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| action(&(), window, cx))
    }
}

impl PreferencesView
{
    /// @brief 전체 기본값은 단축키와 표시 설정을 포함한다. 배치 전용 복원과 구분한다.
    fn restore_defaults(&mut self, cx: &mut Context<Self>)
    {
        if self.saved.is_some() && !self.writing
        {
            self.draft_layout = DesktopDocking::default();
            self.capturing_shortcut = false;
            self.keyboard.clear_conflict();
            self.edit(|draft| *draft = DesktopPreferences::default(), cx);
        }
    }

    /// @brief 상태는 왼쪽, 취소와 적용은 오른쪽에 두고 좁은 창에서는 다음 줄을 사용한다.
    pub(super) fn footer(&self, colors: Option<SystemColors>, cx: &mut Context<Self>) -> Div
    {
        let dirty = self.saved.is_some_and(|saved| saved != self.draft || self.original_layout != self.draft_layout);
        let (message, role) = match &self.status
        {
            Some((text, true)) => (text.clone(), Role::Alert),
            Some((text, false)) => (text.clone(), Role::Status),
            None if dirty => ("미적용 환경설정".to_owned(), Role::Status),
            None => ("저장된 환경설정".to_owned(), Role::Status),
        };
        let (message, detail, role) = if let Some(rejection) = &self.keyboard.rejection
        {
            let (notice, detail) = rejection.notice(self.draft.shortcuts);
            (notice, detail, Role::Alert)
        }
        else
        {
            if self.saved.is_none()
            {
                let cause = message.strip_prefix("E_CONFLICT ").unwrap_or(&message);
                (format!("읽기 전용 · {cause}"), format!("읽기 전용 · {message}"), role)
            }
            else if let Some(cause) = message.strip_prefix("환경설정 저장 실패. E_CONFLICT ")
            {
                (format!("저장 실패 · {cause}"), message, role)
            }
            else
            {
                (message.clone(), message, role)
            }
        };
        let button = |id: &'static str, title: &'static str, index: usize|
        {
            accessibility::system_frame(self.commands.key(id), title, 25 + index as isize, colors, false)
                .track_focus(&self.commands.footer[index]).child(title)
                .focus(|style| style.underline())
        };
        let reset = button("preferences-default", "전체 기본값", 0);
        let cancel_title = if dirty
        {
            "변경 취소"
        }
        else
        {
            "닫기"
        };
        let cancel = button("preferences-cancel", cancel_title, 1);
        let apply = if colors.is_none() && dirty && !self.writing
        {
            crate::workspace::control_frame_base(self.commands.key("preferences-apply"), "설정 적용", 27)
                .track_focus(&self.commands.footer[2]).child("설정 적용")
                .bg(rgb(0x1464ce)).border_1().border_color(rgb(0x1464ce)).text_color(rgb(0xffffff))
                .hover(|style| style.bg(rgb(0x1157b3)))
                .focus(|style| style.underline().border_color(rgb(0x20344c)))
        }
        else
        {
            button("preferences-apply", "설정 적용", 2)
                .when(colors.is_none(), |item| item.text_color(rgb(0x50657c)))
        };
        let actions = div().flex().flex_wrap().justify_end().gap_2()
            .child(self.commands.bind("preferences-default", reset, cx, |view, _, cx| view.restore_defaults(cx)))
            .child(self.commands.bind("preferences-cancel", cancel, cx, |_, window, _| window.remove_window()))
            .child(self.commands.bind("preferences-apply", apply, cx, |view, _, cx| view.apply(cx)));
        div().w_full().flex_none().flex().flex_wrap().items_center().justify_between().gap_2().pt_2()
            .border_t_1().border_color(rgb(colors.map_or(0xd5deea, |palette| palette.foreground)))
            .child(div().id("preferences-status").accessibility_id("preferences-status").role(role)
                .min_w(px(154.)).flex_1().text_sm().aria_label(detail).child(message))
            .child(actions)
    }
}
