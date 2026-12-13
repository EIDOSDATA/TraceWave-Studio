//! @brief 사용자별 화면 크기, 단축키 안내와 입력 초점을 미리 설정한다.

use std::path::PathBuf;

use gpui::{App, Context, Div, Entity, FocusHandle, Global, Role, ScrollHandle, Subscription, Window, div, prelude::*, px, rgb};
use tracewave_core::{DesktopDocking, DesktopPreferences};

use crate::note::Note;
use crate::recent_projects::settings_directory;
use crate::workspace::{label, section_title};

mod accessibility;
mod docking;
mod keyboard;
mod reveal;
pub(crate) use accessibility::{SystemColors, system_colors};
pub(crate) use keyboard::Command as ShortcutCommand;

#[derive(Default)]
struct Applied(DesktopPreferences, DesktopDocking);

impl Global for Applied {}

/// @brief 창을 열기 전에 사용자의 마지막 적용값을 읽는다.
pub(super) fn initialize(cx: &mut App)
{
    let (saved, layout) = settings_directory().and_then(|settings| DesktopPreferences::read_with_docking(&settings).ok())
        .unwrap_or_default();
    cx.set_global(Applied(saved, layout));
}

/// @brief 비동기 저장을 마친 배치만 열려 있는 설계와 결과에 반영한다.
pub(crate) fn layout(cx: &App) -> DesktopDocking
{
    cx.try_global::<Applied>().map(|global| global.1).unwrap_or_default()
}

/// @brief 표시와 단축키의 기존 조회 경로를 유지한다.
pub(super) fn current(cx: &App) -> DesktopPreferences
{
    cx.try_global::<Applied>().map(|global| global.0).unwrap_or_default()
}

/// @brief 운영체제 배율 위에 사용자 설정의 앱 표시 크기를 적용한다.
pub(super) fn scale(window: &mut Window, cx: &App)
{
    window.set_rem_size(px(if current(cx).larger_controls {20.} else {16.}));
}

#[derive(Clone, Copy, PartialEq)]
enum Section
{
    Display,
    Keyboard,
    Accessibility,
}

pub(super) struct PreferencesView
{
    directory: Option<PathBuf>,
    saved: Option<DesktopPreferences>,
    draft: DesktopPreferences,
    original_layout: DesktopDocking,
    draft_layout: DesktopDocking,
    controls: docking::Controls,
    writing: bool,
    display_focus: FocusHandle,
    section: Section,
    body_scroll: ScrollHandle,
    shortcut_query: Entity<Note>,
    shortcut_selection: ShortcutCommand,
    capturing_shortcut: bool,
    keyboard: keyboard::Controls,
    _observe_shortcut_query: Subscription,
    status: Option<(String,bool)>,
}

impl PreferencesView
{
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self
    {
        let directory = settings_directory();
        let read = directory.as_ref().ok_or_else(|| "사용자 상태 폴더를 찾을 수 없습니다.".to_owned())
            .and_then(|path| DesktopPreferences::read_with_docking(path).map_err(|error| error.to_string()));
        let (saved, original_layout, status) = match read
        {
            Ok((saved, layout)) => (Some(saved), layout, None),
            Err(error) => (None, layout(cx), Some((error, true))),
        };
        cx.observe_window_activation(window, |view, window, cx|
        {
            if !window.is_window_active()
            {
                view.capturing_shortcut = false;
            }
            cx.notify();
        }).detach();
        let display_focus = cx.focus_handle().tab_index(1).tab_stop(true);
        display_focus.focus(window,cx);
        let shortcut_query = cx.new(|cx| Note::new("preferences-key-query", "명령 검색 · 이름 또는 단축키", cx).with_tab_index(10));
        let observe_shortcut_query = cx.observe(&shortcut_query, |_, _, cx| cx.notify());
        let body_scroll = ScrollHandle::new();
        let controls = docking::Controls::new(&body_scroll, window, cx);
        let keyboard = keyboard::Controls::new(&body_scroll, &shortcut_query, window, cx);
        Self
        {
            original_layout,
            draft_layout: original_layout,
            controls,
            directory, saved, draft: saved.unwrap_or_else(|| current(cx)), writing: false, display_focus,
            section: Section::Display, body_scroll, shortcut_query, shortcut_selection: ShortcutCommand::Palette,
            capturing_shortcut: false, keyboard,
            _observe_shortcut_query: observe_shortcut_query, status,
        }
    }

    /// @brief 저장 작업이 진행되는 동안에는 설정 창을 닫지 않는다.
    pub(super) fn can_close(&self) -> bool
    {
        !self.writing
    }

    /// @brief 갱신을 기록한 뒤에만 모든 열린 데스크톱 창에 표시 설정을 적용한다.
    fn apply(&mut self, cx: &mut Context<Self>)
    {
        let (Some(directory),Some(saved)) = (&self.directory,self.saved) else
        {
            return;
        };
        if self.writing || (self.draft == saved && self.original_layout == self.draft_layout)
        {
            return;
        }
        let path = directory.clone();
        let selected = self.draft;
        let docking = self.draft_layout;
        let original = self.original_layout;
        self.capturing_shortcut = false;
        self.keyboard.clear_conflict();
        self.writing = true;
        self.status = Some(("환경설정 저장 중".to_owned(),false));
        cx.spawn(async move |entity, cx|
        {
            let outcome = cx.background_executor().spawn(async move
            {
                selected.apply_with_docking(&path, saved, docking, original)
            }).await;
            let _ = entity.update(cx, |view, cx|
            {
                view.writing = false;
                match outcome
                {
                    Ok(()) =>
                    {
                        view.saved = Some(selected);
                        view.original_layout = docking;
                        view.status = Some(("환경설정을 적용했습니다.".to_owned(),false));
                        cx.set_global(Applied(selected, docking));
                        cx.refresh_windows();
                    }
                    Err(error) => view.status = Some((format!("환경설정 저장 실패. {error}"),true)),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    /// @brief 저장이 가능한 상태에서만 초안을 고치고 변경 상태를 갱신한다.
    fn edit(&mut self, update: impl FnOnce(&mut DesktopPreferences), cx: &mut Context<Self>)
    {
        if self.saved.is_some() && !self.writing
        {
            update(&mut self.draft);
            self.status = None;
            cx.notify();
        }
    }

    /// @brief 배치와 접근성, 키보드 편집은 같은 초안을 공유한다.
    fn content(&self, scale_factor: f32, colors: Option<SystemColors>, cx: &mut Context<Self>) -> Div
    {
        let contents = div().flex().flex_col().gap_3().w_full();
        match self.section
        {
            Section::Display => self.display_settings(scale_factor, colors, cx),
            Section::Keyboard => self.keyboard_content(contents, colors, cx),
            Section::Accessibility => self.accessibility_content(contents, scale_factor, colors, cx),
        }
    }
}

impl Render for PreferencesView
{
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement
    {
        scale(window, cx);
        // @brief UI 자동화가 검색창으로 곧바로 이동해도 키 지정 단추에만 입력 대기를 유지한다.
        if self.capturing_shortcut && !self.keyboard.capturing(window)
        {
            self.capturing_shortcut = false;
        }
        let colors = system_colors(current(cx));
        let dirty = self.saved.is_some_and(|saved| saved != self.draft || self.original_layout != self.draft_layout);
        let status = self.status.as_ref().map_or_else(|| {
            if dirty {"미적용 환경설정".to_owned()} else {"저장된 환경설정".to_owned()}
        }, |status| status.0.clone());
        let mut tabs = div().id("preferences-sections").role(Role::TabList).aria_label("환경설정 항목")
            .w_full().flex().flex_wrap().gap_1()
            .when(colors.is_none(), |tabs| tabs.border_b_1().border_color(rgb(0xd5deea)));
        for (index, (section,title,id)) in [
            (Section::Display,"화면 / 배치","preferences-display"),
            (Section::Keyboard,"키보드","preferences-keyboard"),
            (Section::Accessibility,"색상 / 접근성","preferences-accessibility"),
        ].into_iter().enumerate()
        {
            let selected = self.section == section;
            let tab = accessibility::system_control(id, title, 1 + index as isize, colors, selected).role(Role::Tab).aria_selected(selected)
                .when(section == Section::Display, |tab| tab.track_focus(&self.display_focus))
                .when(colors.is_none(), |tab| tab.rounded(px(0.)).border_color(rgb(0xffffff)).bg(rgb(0xffffff))
                    .focus(|style| style.border_color(rgb(0x1464ce)).bg(rgb(0xe7f1ff))))
                .when(colors.is_none() && selected, |tab| tab.border_b_2().border_color(rgb(0x1464ce)).text_color(rgb(0x1157b3)));
            tabs = tabs.child(tab
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    view.section = section;
                    view.body_scroll.set_offset(Default::default());
                    view.capturing_shortcut = false;
                    if section == Section::Keyboard
                    {
                        view.shortcut_query.read(cx).focus.clone().focus(window, cx);
                    }
                    if section == Section::Accessibility
                    {
                        view.controls.focus_accessibility(window, cx);
                    }
                    cx.notify();
                })));
        }
        super::panel().p_3().gap_2()
            .when(colors.is_none(), |panel| panel.bg(rgb(0xffffff)).text_color(rgb(0x20344c)))
            .when_some(colors, |panel, colors| panel.bg(rgb(colors.background)).text_color(rgb(colors.foreground)))
            .capture_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx|
            {
                if view.capturing_shortcut && view.keyboard.capturing(window)
                {
                    cx.stop_propagation();
                    if !event.is_held
                    {
                        view.capture_key(&event.keystroke, window, cx);
                    }
                }
            }))
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx|
            {
                if view.section == Section::Keyboard && view.shortcut_query.read(cx).committed_value().is_none()
                {
                    return;
                }
                if event.keystroke.key == "escape" && !event.is_held && view.can_close()
                {
                    cx.stop_propagation();
                    window.remove_window();
                }
                else if matches!(event.keystroke.key.as_str(), "pageup" | "pagedown")
                {
                    let scroll = &view.body_scroll;
                    let step = scroll.bounds().size.height * 0.85;
                    let delta = if event.keystroke.key == "pageup" {step} else {-step};
                    let offset = scroll.offset();
                    let y = (offset.y + delta).clamp(-scroll.max_offset().y, px(0.));
                    scroll.set_offset(gpui::point(offset.x, y));
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(super::heading("preferences-title","환경설정 / 화면과 키보드".into()))
            .child(tabs)
            .child(div().id("preferences-body").w_full().min_h_0().flex_1().overflow_y_scroll().track_scroll(&self.body_scroll)
                .child(self.content(window.scale_factor(), colors, cx)))
            .child(div().id("preferences-status").accessibility_id("preferences-status")
                .role(if self.status.as_ref().is_some_and(|status| status.1) {Role::Alert} else {Role::Status})
                .aria_label(status.clone()).child(status))
            .child(div().flex().flex_wrap().gap_2()
                .child(accessibility::system_control("preferences-default", "기본값", 25, colors, false)
                    .on_click(cx.listener(|view, _, _, cx|
                    {
                        if view.saved.is_some() && !view.writing
                        {
                            view.draft_layout = DesktopDocking::default();
                            view.capturing_shortcut = false;
                            view.keyboard.clear_conflict();
                            view.edit(|draft| *draft = DesktopPreferences::default(), cx);
                        }
                    })))
                .child(accessibility::system_control("preferences-cancel", if dirty {"변경 취소"} else {"닫기"}, 26, colors, false)
                    .on_click(cx.listener(|view, _, window, _| {
                        if view.can_close()
                        {
                            window.remove_window();
                        }
                    })))
                .child(accessibility::system_control("preferences-apply", "설정 적용", 27, colors, false)
                    .when(colors.is_none() && (!dirty || self.writing), |button| button.text_color(rgb(0x627386)))
                    .on_click(cx.listener(|view, _, _, cx| view.apply(cx)))))
    }
}

/// @brief 설정값을 글자와 UI Automation의 체크 상태로 함께 보여준다.
fn toggle(id: &'static str, title: &'static str, checked: bool, order: isize, colors: Option<SystemColors>) -> gpui::Stateful<Div>
{
    let state = if checked {gpui::accesskit::Toggled::True} else {gpui::accesskit::Toggled::False};
    accessibility::system_frame(id, title, order, colors, false).role(Role::CheckBox).aria_toggled(state)
        .child(format!("{}  {title}", if checked {"✓"} else {"□"}))
}
