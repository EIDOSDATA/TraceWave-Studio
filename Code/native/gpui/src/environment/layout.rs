//! @brief 구성 요소와 경로, 기록을 바꿔도 검사와 닫기 명령을 창 아래에 고정한다.

use super::{EnvironmentView, SECTIONS, Section};
use crate::preferences::{self, SystemColors};
use crate::workspace::control_frame_base;
use gpui::{AccessibleAction, Context, Div, FontWeight, KeyDownEvent, Role, Stateful, Window,
    div, point, prelude::*, px, rgb};

/// @brief Windows 대비 색상 쌍과 기본 스튜디오 색상을 함께 사용한다.
#[derive(Clone, Copy)]
pub(super) struct Palette
{
    pub(super) paper: u32,
    pub(super) ink: u32,
    pub(super) line: u32,
    pub(super) header: u32,
    pub(super) highlight: u32,
    pub(super) highlight_ink: u32,
    pub(super) caution: u32,
    pub(super) success: u32,
}

impl Palette
{
    /// @brief 대비 모드에서도 경고와 정상 상태는 글자로 구분한다.
    fn new(colors: Option<SystemColors>) -> Self
    {
        Self
        {
            paper: colors.map_or(0xffffff, |colors| colors.background),
            ink: colors.map_or(0x20344c, |colors| colors.foreground),
            line: colors.map_or(0xd5deea, |colors| colors.foreground),
            header: colors.map_or(0xf1f4f8, |colors| colors.background),
            highlight: colors.map_or(0x1464ce, |colors| colors.selection),
            highlight_ink: colors.map_or(0xffffff, |colors| colors.selection_text),
            caution: colors.map_or(0x925300, |colors| colors.foreground),
            success: colors.map_or(0x006754, |colors| colors.foreground),
        }
    }
}

impl EnvironmentView
{
    /// @brief 포인터, 탭 선택 명령과 방향키가 같은 탭 및 첫 표시 위치로 이동한다.
    pub(super) fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        self.section = SECTIONS[index].0;
        self.body_scroll.set_offset(Default::default());
        self.tab_focus[index].focus(window, cx);
        cx.notify();
    }

    /// @brief Tab 탐색은 선택을 유지하고 방향키를 눌렀을 때만 탭을 전환한다.
    fn tabs(&self, palette: Palette, cx: &mut Context<Self>) -> Stateful<Div>
    {
        let mut tabs = div().id("environment-sections").accessibility_id("environment-sections")
            .role(Role::TabList).aria_label("환경 진단 보기").flex().flex_none().flex_wrap().w_full()
            .bg(rgb(palette.header)).border_b_1().border_color(rgb(palette.line));
        for (index, (section, title, id)) in SECTIONS.into_iter().enumerate()
        {
            let select = cx.listener(move |view, _: &(), window, cx| view.select(index, window, cx));
            let tab = control_frame_base(id, title, 2 + index as isize).child(title)
                .role(Role::Tab).aria_selected(self.section == section).track_focus(&self.tab_focus[index])
                .px_4().py_2().rounded_none().border_b_2().border_color(rgb(palette.header))
                .when(self.section == section, |tab| tab.bg(rgb(palette.paper))
                    .font_weight(FontWeight::SEMIBOLD).border_color(rgb(palette.highlight)))
                .hover(move |style| style.underline())
                .focus(move |style| style.bg(rgb(palette.highlight)).text_color(rgb(palette.highlight_ink)).underline())
                .on_click(cx.listener(move |view, _, window, cx| view.select(index, window, cx)))
                .on_a11y_action(AccessibleAction::Click, move |_, window, cx| select(&(), window, cx))
                .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
                {
                    let count = SECTIONS.len();
                    let next = match event.keystroke.key.as_str()
                    {
                        "left" => (index + count - 1) % count,
                        "right" => (index + 1) % count,
                        "home" => 0,
                        "end" => count - 1,
                        _ => return,
                    };
                    view.select(next, window, cx);
                    cx.stop_propagation();
                }));
            tabs = tabs.child(tab);
        }
        tabs
    }

    /// @brief 검사 명령은 현재 탭의 적용 또는 미저장 후보 범위를 명시한다.
    fn footer(&self, palette: Palette, cx: &mut Context<Self>) -> Div
    {
        let status = self.status();
        let run = cx.listener(|view, _: &(), window, cx| view.check(window, cx));
        let check = control_frame_base("environment-check", "연결 검사", 1)
            .track_focus(&self.check_focus).px_4().py_2().border_2().border_color(rgb(palette.highlight))
            .bg(rgb(palette.highlight)).text_color(rgb(palette.highlight_ink))
            .focus(move |style| style.underline().border_color(rgb(palette.ink)))
            .hover(|style| style.underline())
            .when(self.checking, |button| button.aria_label("연결 검사 진행 중"))
            .when(self.candidate() && !self.checking, |button| button.aria_label("후보 경로 연결 검사"))
            .child("연결 검사")
            .on_click(cx.listener(|view, _, window, cx| view.check(window, cx)))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| run(&(), window, cx));
        div().w_full().flex().items_center().flex_none().gap_2().border_t_1().border_color(rgb(palette.line)).pt_2()
            .child(div().id("environment-status").accessibility_id("environment-status").role(Role::Status)
                .min_w_0().flex_1().aria_label(status).child(status))
            .when(self.can_close() && self.section == Section::Diagnosis && self.diagnosis.latest().is_some(), |panel|
            {
                panel.child(self.diagnostic_save_button(palette, cx))
            })
            .when(self.can_close() && self.runtime.dirty(), |panel| panel.child(self.paths_footer(palette, cx)))
            .when(self.can_close() && !self.runtime.dirty(), |panel|
            {
                let close = cx.listener(|view, _: &(), window, _|
                {
                    if view.can_close()
                    {
                        window.remove_window();
                    }
                });
                panel.child(control_frame_base("environment-close", "환경 진단 닫기", 5).child("닫기")
                    .px_4().py_2().border_2().border_color(rgb(palette.line))
                    .focus(move |style| style.underline().border_color(rgb(palette.highlight)))
                    .hover(|style| style.underline())
                    .on_click(cx.listener(|view, _, window, _|
                    {
                        if view.can_close()
                        {
                            window.remove_window();
                        }
                    }))
                    .on_a11y_action(AccessibleAction::Click, move |_, window, cx| close(&(), window, cx)))
            })
            .child(check)
    }
}

impl Render for EnvironmentView
{
    /// @brief 환경창의 고정 명령과 본문 스크롤을 분리해 작은 창에서도 검사를 반복할 수 있다.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement
    {
        preferences::scale(window, cx);
        let settings = preferences::current(cx);
        let palette = Palette::new(preferences::system_colors(settings));
        let narrow = window.viewport_size().width < px(650.) || settings.larger_controls;
        let content = match self.section
        {
            Section::Components => self.components(palette, narrow),
            Section::Paths => self.paths_panel(palette, narrow, cx),
            Section::Diagnosis => self.diagnostic_panel(palette, narrow, cx),
        };
        crate::panel().p_3().gap_2().text_sm().bg(rgb(palette.paper)).text_color(rgb(palette.ink))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx|
            {
                match event.keystroke.key.as_str()
                {
                    "escape" if view.can_close() && view.candidate() => view.cancel_paths(window, cx),
                    "escape" if view.request_environment_close(window, cx) => window.remove_window(),
                    "pageup" | "pagedown" =>
                    {
                        let scroll = &view.body_scroll;
                        let step = scroll.bounds().size.height * 0.85;
                        let offset = scroll.offset();
                        let next = if event.keystroke.key == "pageup"
                        {
                            offset.y + step
                        }
                        else
                        {
                            offset.y - step
                        };
                        scroll.set_offset(point(offset.x, next.clamp(-scroll.max_offset().y, px(0.))));
                        cx.notify();
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(div().id("environment-title").accessibility_id("environment-title")
                .role(Role::Heading).aria_level(1).aria_label("환경 / 진단")
                .text_lg().font_weight(FontWeight::SEMIBOLD).child("환경 / 진단"))
            .child(self.tabs(palette, cx))
            .child(div().id("environment-body").accessibility_id("environment-body")
                .role(Role::TabPanel).aria_label(SECTIONS[self.section as usize].1)
                .flex_1().min_h_0().w_full().overflow_y_scroll().track_scroll(&self.body_scroll)
                .child(content))
            .child(self.footer(palette, cx))
    }
}
