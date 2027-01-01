//! @brief 시안의 검색과 적용 범위, 명령별 키·문맥·충돌, 선택 입력과 복원 순서로 배치한다.

use super::{
    Command, DesktopShortcuts, PreferencesView, controls::{self, CAPTURE, COMMAND, HINTS, RESTORE, SCOPE},
    feedback::{Reference, key_status}, search::{self, Scope},
};
use super::super::{SystemColors, accessibility::{system_frame, system_label}, toggle};
use gpui::{Context, Div, Role, div, prelude::*, px, rgb};

/// @brief 필터로 선택이 가려졌을 때 실제로 남은 행이 있어야 다른 명령을 고를 수 있다.
pub(super) fn filtered_hint(selected_visible: bool, matches: usize) -> Option<&'static str>
{
    if matches == 0
    {
        Some("검색어나 적용 범위를 바꿔 다시 찾으세요.")
    }
    else if !selected_visible
    {
        Some("검색 결과에서 명령을 선택하세요.")
    }
    else
    {
        None
    }
}

impl PreferencesView
{
    /// @brief 행과 선택 요약이 같은 시점의 단축키를 가리키도록 한다.
    fn key_reference(&self) -> Reference
    {
        match self.saved
        {
            None => Reference::ReadOnly,
            Some(value) if self.status.changed_elsewhere() => Reference::Applied(value.shortcuts),
            Some(value) => Reference::Stored(value.shortcuts),
        }
    }

    /// @brief 좁은 창에서는 적용 범위가 검색 입력 아래로 내려오게 한다.
    fn key_filters(&self, colors: Option<SystemColors>, cx: &mut Context<Self>) -> Div
    {
        let mut choices = div().flex().flex_wrap().gap_1();
        for (index, scope) in Scope::ALL.into_iter().enumerate()
        {
            let (id, caption) = scope.info();
            let selected = scope == self.keyboard.scope;
            let order = SCOPE + index as isize;
            let button = system_frame(self.commands.key(id), caption, order, colors, selected).px_1().child(caption)
                .when(selected, |button| button.aria_label(format!("{caption} · 선택됨")).underline())
                .when(selected && colors.is_none(), |button| button.bg(rgb(0xe7f1ff)).text_color(rgb(0x1157b3)));
            choices = choices.child(self.key_action(id, order, button, cx, move |view, _, cx|
            {
                view.keyboard.scope = scope;
                cx.notify();
            }));
        }
        div().flex().flex_wrap().gap_2()
            .child(div().min_w(px(220.)).flex_1().flex().flex_col().gap_1()
                .child(self.keyboard.track(controls::SEARCH, div()
                    .id(format!("preferences-search-{}", self.query_generation))
                    .w_full().child(self.shortcut_query.clone()))))
            .child(div().min_w_0().flex().flex_col().gap_1()
                .child(system_label("preferences-shortcut-scope", "적용 범위".to_owned(), colors))
                .child(choices))
    }

    /// @brief 각 명령은 접근성 단추 하나로 남겨 화면 읽기와 직접 실행을 함께 지원한다.
    fn key_rows(&self, query: &str, saved: DesktopShortcuts, colors: Option<SystemColors>, cx: &mut Context<Self>)
        -> (Div, Option<&'static str>)
    {
        let keys = self.draft.shortcuts;
        let enlarged = super::super::current(cx).larger_controls;
        let mut rows = div().id("preferences-shortcut-list").accessibility_id("preferences-shortcut-list")
            .role(Role::Group).aria_label("명령과 단축키").min_w_0().flex().flex_col().gap(px(1.))
            .child(columns(["명령", "단축키", "사용 위치", "상태"].map(str::to_owned), false, enlarged)
                .px_2().py(px(1.)).when(colors.is_none(), |head| head.bg(rgb(0xf1f5fa))));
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
            let status = key_status(command, self.key_reference(), keys, self.keyboard.rejection.as_ref());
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
            let state = status.replace('\n', " · ");
            let name = format!("{title} · {key} · {scope} · {state}{selection}");
            let context = command.context_label();
            let row = system_frame(self.commands.key(id), name, order, colors, selected)
                .w_full().min_w_0().min_h(px(28.)).py(px(1.)).text_sm()
                .when(colors.is_none(), |row| row.rounded(px(0.)).border_color(rgb(0xd5deea))
                    .bg(rgb(background)))
                .when(selected, |row| row.border_l_2())
                .focus(|style| style.underline())
                .when(selected && colors.is_none(), |row| row.border_color(rgb(0x1464ce)))
                .child(columns([title.to_owned(), key.replace(", ", "\n"), context.to_owned(), status_lines(&status)],
                    selected, enlarged));
            rows = rows.child(self.key_action(id, order, row, cx, move |view, _, cx|
            {
                view.shortcut_selection = command;
                cx.notify();
            }));
            count += 1;
            visible |= selected;
        }
        let list = div().min_w_0().child(rows).when(count == 0, |list|
        {
            list.child(system_label("preferences-shortcut-empty", "일치하는 명령 없음".to_owned(), colors))
        });
        (list, filtered_hint(visible, count))
    }

    /// @brief 숨은 행이나 고정 명령에는 편집 동작을 표시하지 않는다.
    fn key_editor(&self, hint: Option<&str>, colors: Option<SystemColors>, cx: &mut Context<Self>) -> Div
    {
        let command = self.shortcut_selection;
        let keys = self.draft.shortcuts;
        let (_, title, _) = command.info();
        if let Some(hint) = hint
        {
            return div().child(system_label("preferences-shortcut-filtered", hint.to_owned(), colors));
        }
        let header = format!("선택한 명령 · {title} · {}", command.shortcut(keys));
        let mut summary = div().min_w_0().flex().flex_wrap().items_center().justify_between().gap_1()
            .line_height(gpui::rems(18. / 16.))
            .child(system_label("preferences-shortcut-selection", header, colors));
        if let Some(comparison) = self.key_reference().summary(command)
        {
            summary = summary.child(system_label("preferences-shortcut-saved", comparison, colors));
        }
        let pane = div().min_w_0().flex().flex_col().gap_1().pt(px(1.)).child(summary);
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
        let capture_id = "preferences-key-capture";
        let restore_id = "preferences-key-restore";
        let capture = system_frame(self.commands.key(capture_id), caption, CAPTURE, colors, self.capturing_shortcut)
            .child(caption);
        let restore = system_frame(self.commands.key(restore_id), "선택 명령 기본값 복원", RESTORE, colors, false)
            .child("선택 명령 기본값 복원");
        pane.child(div().flex().flex_wrap().gap_2()
            .child(self.key_action(capture_id, CAPTURE, capture, cx, move |view, _, cx|
            {
                if view.selected_key(cx) == Some(command)
                {
                    // 검색 중에는 같은 입력란을 유지하고 키 대기에 들어갈 때만 이전 접근성 요청을 만료한다.
                    view.query_generation = uuid::Uuid::new_v4();
                    view.capturing_shortcut = true;
                    cx.notify();
                }
            }))
            .child(self.key_action(restore_id, RESTORE, restore, cx, move |view, window, cx|
            {
                if let Some(key) = command.number(DesktopShortcuts::default())
                {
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
        let (rows, hint) = self.key_rows(&query, saved, colors, cx);
        let writable = self.saved.is_some() && !self.writing;
        // 키 충돌 중에는 하단 안내와 단추가 두 줄을 차지하므로 본문의 여백만 줄인다.
        let rejected = self.keyboard.rejection.is_some();
        contents.min_w_0().gap_1().when(rejected, |pane| pane.gap(px(3.)))
            .child(self.key_filters(colors, cx))
            .child(rows)
            .child(self.key_editor(hint, colors, cx))
            .child(system_label("preferences-shortcut-policy",
                "F2~F9 지정 · 명령 찾기 Ctrl+Shift+P · Tab, Esc, Ctrl+S 고정".to_owned(), colors)
                .aria_value("F2부터 F9까지 사용 · 명령 찾기는 Ctrl+Shift+P도 가능 · Tab, Esc, Ctrl+S는 고정")
                .p_2().when(rejected, |label| label.py(px(1.)).line_height(gpui::rems(18. / 16.)))
                .when(colors.is_none(), |label| label.bg(rgb(0xeaf3ff))))
            .when(writable, |pane|
            {
                let id = "preferences-hints";
                let hints = toggle(self.commands.key(id), crate::preferences::HINTS_LABEL, self.draft.keyboard_hints, HINTS, colors);
                pane.child(self.key_action(id, HINTS, hints, cx, |view, _, cx|
                {
                    view.edit(|draft| draft.keyboard_hints = !draft.keyboard_hints, cx);
                }))
            })
    }
}

/// @brief 네 어절로 된 명령과 사용 위치를 두 어절씩 묶고 명시한 줄바꿈은 유지한다.
pub(super) fn phrase_pair(text: &str) -> Option<(&str, &str)>
{
    if text.contains('\n')
    {
        return None;
    }
    let mut spaces = text.match_indices(' ');
    let (middle, _) = spaces.nth(1)?;
    spaces.next()?;
    if spaces.next().is_some()
    {
        return None;
    }
    Some((&text[..middle], &text[middle + 1..]))
}

/// @brief 명령 이름과 ‘사용 중’을 어절 단위로 배치하고 화면 읽기용 원문은 그대로 둔다.
pub(super) fn status_lines(status: &str) -> String
{
    let Some(name) = status.strip_suffix(" 사용 중") else
    {
        return status.to_owned();
    };
    let (prefix, owner) = name.split_at(name.rfind('\n').map_or(0, |at| at + 1));
    if let Some((first, second)) = phrase_pair(owner)
    {
        format!("{prefix}{first}\n{second} 사용 중")
    }
    else
    {
        format!("{prefix}{owner}\n사용 중")
    }
}

/// @brief 확대할 때는 명령과 사용 위치의 어절 묶음을 다음 줄로 넘기고 단축키와 상태는 그대로 표시한다.
fn columns(values: [String; 4], selected: bool, enlarged: bool) -> Div
{
    // @brief 확대해도 Ctrl+Shift+P가 한 줄에 들어오도록 명령과 사용 위치의 폭을 나눠 쓴다.
    let (title, key, context) = if enlarged
    {
        (114., 120., 121.)
    }
    else
    {
        (150., 90., 115.)
    };
    // 확대 글자는 유지하고 두 줄짜리 명령도 여섯 행과 키 입력 단추를 함께 읽을 수 있게 한다.
    div().min_w_0().w_full().flex().flex_wrap().items_start().gap_2().text_sm().line_height(gpui::rems(18. / 16.))
        .children(values.into_iter().enumerate().map(|(index, value)|
        {
            let column = div().min_w_0()
                .when(selected && index < 2, |column| column.font_weight(gpui::FontWeight::SEMIBOLD))
                .when(index == 0, |column| column.w(px(title)))
                .when(index == 1, |column| column.w(px(key)))
                .when(index == 2, |column| column.flex_1().min_w(px(context)))
                .when(index == 3, |column| column.w(px(146.)));
            if matches!(index, 0 | 2)
            {
                if let Some((first, second)) = phrase_pair(&value)
                {
                    return column.flex().flex_wrap().gap_x_1()
                        .child(div().flex_none().max_w_full().child(first.to_owned()))
                        .child(div().flex_none().max_w_full().child(second.to_owned()));
                }
            }
            column.child(value)
        }))
}
