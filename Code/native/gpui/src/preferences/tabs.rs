//! @brief 환경설정 탭의 순환 이동과 본문 진입을 구별하고 이전 탭의 입력 요청을 만료시킨다.

use super::{Context, Div, FocusHandle, PreferencesView, Role, Section, SystemColors, Window, accessibility, div, px, rgb};
use gpui::{KeyDownEvent, Stateful, prelude::*};

const TABS: [(Section, &str, &str); 3] = [
    (Section::Display, "화면 배치", "preferences-display"),
    (Section::Keyboard, "키보드", "preferences-keyboard"),
    (Section::Accessibility, "색상과 접근성", "preferences-accessibility"),
];

pub(super) const COUNT: usize = TABS.len();

/// @brief 탭에 초점이 있을 때만 방향키와 처음·끝 이동을 해석한다.
fn destination(index: usize, key: &str) -> Option<usize>
{
    match key
    {
        "left" => Some((index + COUNT - 1) % COUNT),
        "right" => Some((index + 1) % COUNT),
        "home" => Some(0),
        "end" => Some(COUNT - 1),
        _ => None,
    }
}

impl PreferencesView
{
    /// @brief 본문 이름과 초점 복귀에 같은 탭 순서를 사용한다.
    fn active_tab_index(&self) -> usize
    {
        TABS.iter().position(|item| item.0 == self.section).unwrap_or(0)
    }

    /// @brief 보조 기술에도 선택한 탭의 제목으로 본문을 알린다.
    pub(super) fn active_tab_title(&self) -> &'static str
    {
        TABS[self.active_tab_index()].1
    }

    /// @brief 본문에서 초점을 복구할 수 없을 때 현재 탭으로 돌아간다.
    pub(super) fn active_tab(&self) -> &FocusHandle
    {
        &self.tab_focus[self.active_tab_index()]
    }

    /// @brief 방향키는 탭에 머물고, 명시적 실행은 편집 가능한 첫 항목으로 진입한다.
    fn select_tab(&mut self, index: usize, enter: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        self.reset_key_input();
        self.review = None;
        let section = TABS[index].0;
        if self.section != section
        {
            self.query_generation = uuid::Uuid::new_v4();
            self.section = section;
        }
        self.body_scroll.set_offset(Default::default());
        if enter && section == Section::Keyboard
        {
            self.shortcut_query.read(cx).focus.clone().focus(window, cx);
        }
        else if enter && section == Section::Accessibility && self.saved.is_some()
        {
            self.controls.focus_accessibility(window, cx);
        }
        else
        {
            self.tab_focus[index].focus(window, cx);
        }
        cx.notify();
    }

    /// @brief 탭의 노출 이름과 자동화 ID는 유지하고 현재 창의 초안에서만 명령을 실행한다.
    pub(super) fn tabs(&self, colors: Option<SystemColors>, cx: &mut Context<Self>) -> Stateful<Div>
    {
        let mut tabs = div().id("preferences-sections").role(Role::TabList).aria_label("환경설정 항목")
            .w_full().flex().flex_wrap().gap_1()
            .when(colors.is_none(), |tabs| tabs.border_b_1().border_color(rgb(0xd5deea)));
        for (index, (section, title, id)) in TABS.into_iter().enumerate()
        {
            let selected = self.section == section;
            let key = self.commands.key(id);
            let tab = accessibility::system_frame(key.clone(), title, 1 + index as isize, colors, selected)
                .child(title).role(Role::Tab).aria_selected(selected)
                .track_focus(&self.tab_focus[index])
                .when(colors.is_none(), |tab| tab.rounded(px(0.)).border_color(rgb(0xffffff)).bg(rgb(0xffffff))
                    .focus(|style| style.border_color(rgb(0x1464ce)).bg(rgb(0xe7f1ff))))
                .when(colors.is_none() && selected, |tab| tab.border_b_2().border_color(rgb(0x1464ce)).text_color(rgb(0x1157b3)))
                .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
                {
                    if !view.writing && !event.keystroke.modifiers.modified() && view.commands.key(id) == key
                        && view.tab_focus[index].is_focused(window)
                        && let Some(next) = destination(index, &event.keystroke.key)
                    {
                        cx.stop_propagation();
                        view.select_tab(next, false, window, cx);
                    }
                }));
            tabs = tabs.child(self.commands.bind(id, tab, cx, move |view, window, cx|
            {
                view.select_tab(index, true, window, cx);
            }));
        }
        tabs
    }
}

/// @brief 첫 탭과 끝 탭 사이를 순환하며 문자 입력과 Tab은 가로채지 않는다.
#[test]
fn arrows_wrap_and_other_keys_pass_through()
{
    assert_eq!(destination(0, "left"), Some(COUNT - 1));
    assert_eq!(destination(COUNT - 1, "right"), Some(0));
    for index in 0..COUNT
    {
        assert_eq!(destination(index, "home"), Some(0));
        assert_eq!(destination(index, "end"), Some(COUNT - 1));
        assert_eq!(destination(index, "tab"), None);
        assert_eq!(destination(index, "a"), None);
    }
}
