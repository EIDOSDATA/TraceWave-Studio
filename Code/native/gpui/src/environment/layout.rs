//! @brief 구성 요소와 경로, 기록을 바꿔도 검사와 닫기 명령을 창 아래에 고정한다.

use super::{EnvironmentView, SECTIONS, Section};
use crate::preferences::{self, SystemColors};
use crate::workspace::control_frame_base;
use gpui::{Context, Div, FontWeight, KeyDownEvent, Role, Stateful, Window,
    div, point, prelude::*, px, rgb};

/// @brief Windows 대비 색상 쌍과 기본 스튜디오 색상을 함께 사용한다.
#[derive(Clone, Copy)]
pub(super) struct Palette
{
    pub(super) focus: preferences::CommandFocus,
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
            focus: preferences::CommandFocus::new(colors),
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
        self.probe.invalidate();
        self.section = SECTIONS[index].0;
        self.body_scroll.set_offset(Default::default());
        self.tab_focus[index].focus(window, cx);
        if self.section == Section::Paths
        {
            self.reveal_candidate(self.tab_focus[index].clone(), window, cx);
        }
        else if self.section == Section::Diagnosis
        {
            self.restore_record(window, cx);
        }
        cx.notify();
    }

    /// @brief Tab 탐색은 선택을 유지하고 방향키를 눌렀을 때만 탭을 전환한다.
    fn tabs(&self, palette: Palette, cx: &mut Context<Self>) -> Stateful<Div>
    {
        let mut tabs = div().id("environment-sections").accessibility_id("environment-sections")
            .role(Role::TabList).aria_label("환경 진단 보기").flex().flex_none().flex_wrap().w_full()
            .bg(rgb(palette.header)).border_b_1().border_color(rgb(palette.line));
        let generation = self.probe.generation();
        for (index, (section, title, id)) in SECTIONS.into_iter().enumerate()
        {
            let tab = control_frame_base(format!("{id}-{generation}"), title, 2 + index as isize)
                .accessibility_id(id).child(title)
                .role(Role::Tab).aria_selected(self.section == section).track_focus(&self.tab_focus[index])
                .px_4().py_2().rounded_none().border_b_2().border_color(rgb(palette.header))
                .when(self.section == section, |tab| tab.bg(rgb(palette.paper))
                    .font_weight(FontWeight::SEMIBOLD).border_color(rgb(palette.highlight)))
                .hover(move |style| style.underline())
                .focus(move |style| palette.focus.apply(style))
                .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
                {
                    if view.probe.generation() != generation
                    {
                        return;
                    }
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
            tabs = tabs.child(super::controls::activate(tab, cx, move |view, window, cx|
            {
                if view.probe.generation() == generation
                {
                    view.select(index, window, cx);
                }
            }));
        }
        tabs
    }

    /// @brief 검사 명령은 현재 탭의 적용 또는 미저장 후보 범위를 명시한다.
    fn footer(&self, palette: Palette, narrow: bool, cx: &mut Context<Self>) -> Div
    {
        let status = self.status();
        let visible = if narrow && self.candidate() && self.probe.running.is_none()
        {
            status.replacen(" · ", "\n", 1)
        }
        else if narrow && self.section == Section::Diagnosis && self.runtime.dirty()
        {
            // 경로 변경 보기와 저장 단추가 함께 있을 때 적용 경로를 한 줄로 유지한다.
            status.replacen(" · 현재 ", "\n현재\n", 1)
        }
        else
        {
            status.clone()
        };
        div().w_full().flex().items_center().flex_none().gap_2().border_t_1().border_color(rgb(palette.line)).pt_2()
            .child(div().id("environment-status").accessibility_id("environment-status").role(Role::Status)
                .min_w_0().flex_1().aria_label(status).child(visible))
            .when(self.can_close() && self.section == Section::Diagnosis && self.diagnosis.latest().is_some(), |panel|
            {
                panel.child(self.diagnostic_save_button(palette, cx))
            })
            .when(self.can_close() && self.runtime.dirty(), |panel| panel.child(self.paths_footer(palette, cx)))
            .when(self.can_close() && !self.runtime.dirty(), |panel|
            {
                let generation = self.probe.generation();
                // 기록이 있을 때에는 탭에서 선택한 기록과 작업자로 바로 진입한다.
                let order = if self.section == Section::Diagnosis && self.diagnosis.latest().is_some()
                {
                    24
                }
                else
                {
                    5
                };
                let button = control_frame_base(format!("environment-close-{generation}"), "환경 진단 닫기", order)
                    .accessibility_id("environment-close").child("닫기")
                    .px_4().py_2().border_2().border_color(rgb(palette.line))
                    .focus(move |style| palette.focus.apply(style))
                    .hover(|style| style.underline());
                panel.child(super::controls::activate(button, cx, move |view, window, _|
                {
                    if view.probe.generation() == generation && view.can_close() && !view.runtime.dirty()
                    {
                        window.remove_window();
                    }
                }))
            })
            .child(self.check_button(palette, cx))
    }
}

impl Render for EnvironmentView
{
    /// @brief 환경창의 고정 명령과 본문 스크롤을 분리해 작은 창에서도 검사를 반복할 수 있다.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement
    {
        self.refresh_paths();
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
                    "escape" => view.escape(event, window, cx),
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
                .role(Role::Heading).aria_level(1).aria_label("환경 진단")
                .text_lg().font_weight(FontWeight::SEMIBOLD).child("환경 진단"))
            .child(self.tabs(palette, cx))
            .when(self.section == Section::Paths, |panel| panel.when_some(self.runtime.reminder(), |panel, text|
            {
                panel.child(div().id("environment-path-notice").accessibility_id("environment-path-notice")
                    .role(Role::Status).aria_label(text.to_owned()).flex_none().child(text.to_owned()))
            }))
            .child(div().id("environment-body").accessibility_id("environment-body")
                .role(Role::TabPanel).aria_label(SECTIONS[self.section as usize].1)
                .flex_1().min_h_0().w_full().overflow_y_scroll().track_scroll(&self.body_scroll)
                .child(content))
            .child(self.footer(palette, narrow, cx))
    }
}
