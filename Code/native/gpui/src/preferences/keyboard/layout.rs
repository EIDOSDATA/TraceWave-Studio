//! @brief 시안의 검색과 적용 범위, 명령별 키·문맥·충돌, 선택 입력과 복원 순서로 배치한다.

use super::{
    Command, DesktopShortcuts, PreferencesView, controls::{self, CAPTURE, COMMAND, HINTS, RESTORE, SCOPE},
    search::{self, Scope},
};
use super::super::{SystemColors, accessibility::{system_control, system_frame, system_label}, toggle};
use gpui::{Context, Div, Role, div, prelude::*, px, rgb};

impl PreferencesView
{
    /// @brief 좁은 창에서는 적용 범위가 검색 입력 아래로 내려오게 한다.
    fn key_filters(&self, colors: Option<SystemColors>, cx: &mut Context<Self>) -> Div
    {
        let mut choices = div().flex().flex_wrap().gap_1();
        for (index, scope) in Scope::ALL.into_iter().enumerate()
        {
            let (id, caption) = scope.info();
            let selected = scope == self.keyboard.scope;
            let order = SCOPE + index as isize;
            let button = system_control(id, caption, order, colors, selected)
                .when(selected, |button| button.aria_label(format!("{caption} · 선택됨")).underline())
                .when(selected && colors.is_none(), |button| button.bg(rgb(0xe7f1ff)).text_color(rgb(0x1157b3)));
            choices = choices.child(self.keyboard.command(order, button, cx, move |view, _, cx|
            {
                view.capturing_shortcut = false;
                view.keyboard.scope = scope;
                cx.notify();
            }));
        }
        div().flex().flex_wrap().gap_2()
            .child(div().min_w(px(220.)).flex_1().flex().flex_col().gap_1()
                .child(self.keyboard.track(controls::SEARCH, self.shortcut_query.clone())))
            .child(div().min_w_0().flex().flex_col().gap_1()
                .child(system_label("preferences-shortcut-scope", "적용 범위".to_owned(), colors))
                .child(choices))
    }

    /// @brief 충돌하는 키를 붙잡고 있는 명령은 다른 범위를 선택해도 식별할 수 있다.
    fn key_status(&self, command: Command, saved: DesktopShortcuts) -> String
    {
        if let Some((selected, owner)) = self.keyboard.conflict
        {
            if command == selected
            {
                return format!("{} 사용 중", owner.info().1);
            }
            if command == owner
            {
                return "기존 키 유지".to_owned();
            }
        }
        if command.number(saved).is_none()
        {
            "고정 키".to_owned()
        }
        else if command.number(saved) != command.number(self.draft.shortcuts)
        {
            format!("미적용 · 기존 {}", command.shortcut(saved))
        }
        else
        {
            "없음".to_owned()
        }
    }

    /// @brief 각 명령은 접근성 단추 하나로 남겨 화면 읽기와 직접 실행을 함께 지원한다.
    fn key_rows(&self, query: &str, saved: DesktopShortcuts, colors: Option<SystemColors>, cx: &mut Context<Self>)
        -> (Div, bool)
    {
        let keys = self.draft.shortcuts;
        let mut rows = div().id("preferences-shortcut-list").accessibility_id("preferences-shortcut-list")
            .role(Role::Group).aria_label("명령과 단축키").min_w_0().flex().flex_col().gap_1()
            .child(columns(["명령", "단축키", "사용 문맥", "충돌 여부"].map(str::to_owned))
                .px_2().py_1().when(colors.is_none(), |head| head.bg(rgb(0xf1f5fa))));
        let mut count = 0;
        let mut visible = false;
        for (index, command) in Command::ALL.into_iter().enumerate()
        {
            if !search::matches(command, self.keyboard.scope, query, keys, saved)
            {
                continue;
            }
            let (id, title, scope) = command.info();
            let order = COMMAND + index as isize;
            let key = command.shortcut(keys);
            let selected = command == self.shortcut_selection;
            let status = self.key_status(command, saved);
            let selection = if selected
            {
                " · 선택됨"
            }
            else
            {
                ""
            };
            let background = if selected
            {
                0xe7f1ff
            }
            else
            {
                0xffffff
            };
            let name = format!("{title} · {key} · {scope} · {status}{selection}");
            let row = system_frame(format!("preferences-shortcut-{id}"), name, order, colors, selected)
                .w_full().min_w_0().text_sm()
                .when(colors.is_none(), |row| row.rounded(px(0.)).border_color(rgb(0xd5deea))
                    .bg(rgb(background)))
                .when(selected, |row| row.border_l_2().underline())
                .child(columns([title.to_owned(), key, scope.to_owned(), status]));
            rows = rows.child(self.keyboard.command(order, row, cx, move |view, _, cx|
            {
                view.shortcut_selection = command;
                view.capturing_shortcut = false;
                view.keyboard.clear_conflict();
                if view.saved.is_some() && !view.writing
                {
                    view.status = None;
                }
                cx.notify();
            }));
            count += 1;
            visible |= selected;
        }
        let list = div().min_w_0().child(rows).when(count == 0, |list|
        {
            list.child(system_label("preferences-shortcut-empty", "일치하는 명령 없음".to_owned(), colors))
        });
        (list, visible)
    }

    /// @brief 숨은 행이나 고정 명령에는 편집 동작을 표시하지 않는다.
    fn key_editor(&self, visible: bool, colors: Option<SystemColors>, cx: &mut Context<Self>) -> Div
    {
        let command = self.shortcut_selection;
        let keys = self.draft.shortcuts;
        let (_, title, _) = command.info();
        if !visible
        {
            return div().child(system_label("preferences-shortcut-filtered",
                "검색 결과에서 변경할 명령을 선택하세요.".to_owned(), colors));
        }
        let header = format!("선택한 명령 · {title} · {}", command.shortcut(keys));
        let mut pane = div().min_w_0().flex().flex_col().gap_1()
            .child(system_label("preferences-shortcut-selection", header, colors));
        if let Some(saved) = self.saved
        {
            pane = pane.child(system_label("preferences-shortcut-saved", format!("저장값 {} · 기본값 {}",
                command.shortcut(saved.shortcuts), command.shortcut(DesktopShortcuts::default())), colors));
        }
        if command.number(keys).is_none()
        {
            return pane.child(system_label("preferences-shortcut-fixed",
                "이 키는 이동·취소·저장을 위해 고정됩니다.".to_owned(), colors));
        }
        if self.selected_key(cx).is_none()
        {
            return pane;
        }
        let caption = if self.capturing_shortcut
        {
            "새 키를 누르십시오 · Esc 취소"
        }
        else
        {
            "키 입력 받기"
        };
        let capture = system_control("preferences-key-capture", caption, CAPTURE, colors, self.capturing_shortcut);
        let restore = system_control("preferences-key-restore", "선택 명령 기본값 복원", RESTORE, colors, false);
        pane.child(div().flex().flex_wrap().gap_2()
            .child(self.keyboard.command(CAPTURE, capture, cx, move |view, _, cx|
            {
                if view.selected_key(cx) == Some(command)
                {
                    view.keyboard.clear_conflict();
                    view.capturing_shortcut = true;
                    view.status = None;
                    cx.notify();
                }
            }))
            .child(self.keyboard.command(RESTORE, restore, cx, move |view, window, cx|
            {
                if let Some(key) = command.number(DesktopShortcuts::default())
                {
                    view.capturing_shortcut = false;
                    view.set_shortcut(command, key, cx);
                    view.focus_after_change(window, cx);
                }
            })))
    }

    /// @brief 읽기 전용 복구 상태에서는 검색과 범위 조회만 허용한다.
    pub(in crate::preferences) fn keyboard_content(
        &self, contents: Div, colors: Option<SystemColors>, cx: &mut Context<Self>,
    ) -> Div
    {
        let query = self.shortcut_query.read(cx).value().to_owned();
        let saved = self.saved.unwrap_or(self.draft).shortcuts;
        let (rows, selected) = self.key_rows(&query, saved, colors, cx);
        let writable = self.saved.is_some() && !self.writing;
        contents.min_w_0().gap_2()
            .child(self.key_filters(colors, cx))
            .child(rows)
            .child(self.key_editor(selected, colors, cx))
            .child(system_label("preferences-shortcut-policy",
                "F2~F9로 지정 · 명령 찾기는 Ctrl+Shift+P 허용 · 탭 이동, Esc와 Ctrl+S는 고정".to_owned(), colors)
                .p_2().when(colors.is_none(), |label| label.bg(rgb(0xeaf3ff))))
            .when(writable, |pane|
            {
                let hints = toggle("preferences-hints", crate::preferences::HINTS_LABEL, self.draft.keyboard_hints, HINTS, colors);
                pane.child(self.keyboard.command(HINTS, hints, cx, |view, _, cx|
                {
                    view.capturing_shortcut = false;
                    view.edit(|draft| draft.keyboard_hints = !draft.keyboard_hints, cx);
                }))
            })
    }
}

/// @brief 열의 내용을 잘라내지 않고 부족한 폭만큼 다음 줄에 배치한다.
fn columns(values: [String; 4]) -> Div
{
    div().min_w_0().w_full().flex().flex_wrap().gap_1().text_sm()
        .children(values.into_iter().enumerate().map(|(index, value)|
        {
            div().min_w_0()
                .when(index == 0, |column| column.w(px(148.)))
                .when(index == 1, |column| column.w(px(108.)))
                .when(index == 2, |column| column.flex_1().min_w(px(115.)))
                .when(index == 3, |column| column.w(px(139.)))
                .child(value)
        }))
}
