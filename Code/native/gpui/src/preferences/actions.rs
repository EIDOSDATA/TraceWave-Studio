//! @brief 환경설정 초안에 연결한 명령과 고정 하단 단추의 초점을 관리한다.

use super::{DesktopDocking, DesktopPreferences, PreferencesView, SystemColors, accessibility};
use gpui::{AccessibleAction, ClickEvent, Context, Div, FocusHandle, Stateful, Window, div, prelude::*, px, rgb};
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

    /// @brief 검토를 시작할 때 변경 취소 대신 계속 편집에 초점을 둔다.
    pub(super) fn focus_continue(&self, window: &mut Window, cx: &mut Context<PreferencesView>)
    {
        self.footer[0].focus(window, cx);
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
            .on_click(move |event, window, cx|
            {
                // @brief 계속 편집과 같은 위치에 나타난 전체 기본값은 새로 누를 때만 실행한다.
                if id == "preferences-default" && let ClickEvent::Mouse(mouse) = event && mouse.up.click_count > 1
                {
                    return;
                }
                click(&(), window, cx);
            })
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
        let dirty = self.dirty();
        let (message, detail, role) = self.feedback();
        let button = |id: &'static str, title: &'static str, index: usize|
        {
            accessibility::system_frame(self.commands.key(id), title, 25 + index as isize, colors, false)
                .track_focus(&self.commands.footer[index]).child(title)
                .focus(|style| style.underline())
        };
        let mut actions = div().flex().flex_wrap().justify_end().gap_2();
        if self.review.is_some()
        {
            let resume = button("preferences-continue", "계속 편집", 0);
            actions = actions.child(self.commands.bind("preferences-continue", resume, cx, |view, window, cx|
            {
                view.resume(window, cx);
            }));
        }
        else if self.saved.is_some()
        {
            let reset = button("preferences-default", "전체 기본값", 0);
            actions = actions.child(self.commands.bind("preferences-default", reset, cx, |view, _, cx|
            {
                view.restore_defaults(cx);
            }));
        }
        let cancel_title = if dirty
        {
            "변경 취소"
        }
        else
        {
            "닫기"
        };
        let cancel = button("preferences-cancel", cancel_title, 1);
        let apply_title = if dirty && self.status.changed_elsewhere() && !self.writing
        {
            "저장 재시도"
        }
        else
        {
            "설정 적용"
        };
        let apply = if colors.is_none() && dirty && !self.writing
        {
            crate::workspace::control_frame_base(self.commands.key("preferences-apply"), apply_title, 27)
                .track_focus(&self.commands.footer[2]).child(apply_title)
                .bg(rgb(0x1464ce)).border_1().border_color(rgb(0x1464ce)).text_color(rgb(0xffffff))
                .hover(|style| style.bg(rgb(0x1157b3)))
                .focus(|style| style.underline().border_color(rgb(0x20344c)))
        }
        else
        {
            button("preferences-apply", apply_title, 2)
                .when(colors.is_none(), |item| item.text_color(rgb(0x50657c)))
        };
        let actions = actions
            .child(self.commands.bind("preferences-cancel", cancel, cx, |_, window, _| window.remove_window()))
            .when(self.saved.is_some(), |row|
            {
                row.child(self.commands.bind("preferences-apply", apply, cx, |view, _, cx| view.apply(cx)))
            });
        // 충돌 안내는 키를 점유한 명령과 다음 동작을 구분하고 그 아래에 단추를 배치한다.
        let rejected = self.keyboard.rejection.is_some();
        let status = div().id("preferences-status").accessibility_id("preferences-status").role(role)
            .text_sm().aria_label(detail);
        let status = if rejected
        {
            status.w_full().flex().flex_wrap().gap_x_3().children(message.lines().map(|line|
            {
                div().flex_none().max_w_full().child(line.to_owned())
            }))
        }
        else
        {
            status.min_w(px(154.)).flex_1().child(message)
        };
        div().w_full().flex_none().flex().flex_wrap().items_center().justify_between().gap_2().pt_2()
            .border_t_1().border_color(rgb(colors.map_or(0xd5deea, |palette| palette.foreground)))
            .child(status)
            .child(actions.when(rejected, |row| row.w_full()))
    }
}
