//! @brief 사용자별 화면 크기, 단축키 안내와 입력 초점을 미리 설정한다.

use std::path::PathBuf;

use gpui::{App, Context, Div, Entity, FocusHandle, Global, Role, ScrollHandle, Subscription, Window, div, prelude::*, px, rgb};
use tracewave_core::{DesktopDocking, DesktopPreferences};

use crate::note::Note;
use crate::recent_projects::settings_directory;
use crate::workspace::{label, section_title};

mod accessibility;
mod actions;
mod close;
mod docking;
mod keyboard;
mod status;
mod tabs;

pub(crate) use close::allow_main_close;
pub(crate) use accessibility::{CommandFocus, InputFrame, SystemColors, system_colors};
pub(crate) use keyboard::Command as ShortcutCommand;

const HINTS_LABEL: &str = "작업 영역 단축키 안내";

#[derive(Default)]
struct Applied
{
    settings: DesktopPreferences,
    layout: DesktopDocking,
    shortcut_generation: uuid::Uuid,
}

impl Applied
{
    /// @brief 실제 단축키가 바뀐 저장에서만 이전 키로 검색한 명령을 만료시킨다.
    fn updated(&self, settings: DesktopPreferences, layout: DesktopDocking) -> Self
    {
        let shortcut_generation = if self.settings.shortcuts != settings.shortcuts
        {
            uuid::Uuid::new_v4()
        }
        else
        {
            self.shortcut_generation
        };
        Self { settings, layout, shortcut_generation }
    }
}

impl Global for Applied {}

/// @brief 창을 열기 전에 사용자의 마지막 적용값을 읽는다.
pub(super) fn initialize(cx: &mut App)
{
    let (saved, layout) = settings_directory().and_then(|settings| DesktopPreferences::read_with_docking(&settings).ok())
        .unwrap_or_default();
    cx.set_global(Applied::default().updated(saved, layout));
}

/// @brief 비동기 저장을 마친 배치만 열려 있는 설계와 결과에 반영한다.
pub(crate) fn layout(cx: &App) -> DesktopDocking
{
    cx.try_global::<Applied>().map(|global| global.layout).unwrap_or_default()
}

/// @brief 표시와 단축키의 기존 조회 경로를 유지한다.
pub(super) fn current(cx: &App) -> DesktopPreferences
{
    cx.try_global::<Applied>().map(|global| global.settings).unwrap_or_default()
}

/// @brief 창을 그리는 사이에 원래 키로 되돌아와도 직전의 검색 요청과 구분한다.
pub(super) fn shortcut_generation(cx: &App) -> uuid::Uuid
{
    cx.try_global::<Applied>().map(|global| global.shortcut_generation).unwrap_or_default()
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
    commands: actions::Commands,
    writing: bool,
    tab_focus: [FocusHandle; tabs::COUNT],
    query_generation: uuid::Uuid,
    review: Option<FocusHandle>,
    section: Section,
    body_scroll: ScrollHandle,
    shortcut_query: Entity<Note>,
    shortcut_selection: ShortcutCommand,
    capturing_shortcut: bool,
    keyboard: keyboard::Controls,
    _observe_shortcut_query: Subscription,
    status: status::SaveState,
}

impl PreferencesView
{
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self
    {
        let directory = settings_directory();
        let read = directory.as_ref().ok_or_else(|| "사용자 상태 폴더를 찾을 수 없습니다.".to_owned())
            .and_then(|path| DesktopPreferences::read_with_docking(path).map_err(|error| error.to_string()));
        let applied = (current(cx), layout(cx));
        let (saved, original_layout, status) = match status::editable_selection(applied, read)
        {
            Ok((saved, layout)) => (Some(saved), layout, None),
            Err(error) => (None, applied.1, Some(status::Notice::read_only(error))),
        };
        cx.observe_window_activation(window, |view, window, cx|
        {
            if !window.is_window_active()
            {
                view.stop_capture();
            }
            cx.notify();
        }).detach();
        let tab_focus = std::array::from_fn(|index| cx.focus_handle().tab_index(1 + index as isize).tab_stop(true));
        tab_focus[0].focus(window, cx);
        let shortcut_query = cx.new(|cx| Note::new("preferences-key-query", "명령 검색 · 이름 또는 단축키", cx).with_tab_index(10));
        let observe_shortcut_query = cx.observe(&shortcut_query, |view, query, cx|
        {
            if view.keyboard.query_changed(query.read(cx))
            {
                view.reset_key_input();
            }
            cx.notify();
        });
        let body_scroll = ScrollHandle::new();
        let controls = docking::Controls::new(&body_scroll, window, cx);
        let keyboard = keyboard::Controls::new(&body_scroll, &shortcut_query, window, cx);
        Self
        {
            original_layout,
            draft_layout: original_layout,
            controls, commands: actions::Commands::new(cx),
            directory, saved, draft: saved.unwrap_or_else(|| current(cx)), writing: false,
            tab_focus, query_generation: uuid::Uuid::new_v4(), review: None,
            section: Section::Display, body_scroll, shortcut_query, shortcut_selection: ShortcutCommand::Palette,
            capturing_shortcut: false, keyboard,
            _observe_shortcut_query: observe_shortcut_query, status: status::SaveState::new(status),
        }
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
        self.reset_key_input();
        self.review = None;
        self.writing = true;
        self.status.begin();
        cx.spawn(async move |entity, cx|
        {
            let outcome = cx.background_executor().spawn(async move
            {
                selected.apply_with_docking_if_unchanged(&path, saved, docking, original)
            }).await;
            let _ = entity.update(cx, |view, cx|
            {
                view.commands.invalidate();
                view.writing = false;
                if view.status.finish(outcome)
                {
                    view.saved = Some(selected);
                    view.original_layout = docking;
                    let applied = cx.global::<Applied>().updated(selected, docking);
                    cx.set_global(applied);
                    cx.refresh_windows();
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
            self.commands.invalidate();
            update(&mut self.draft);
            self.after_edit();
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
        if !self.keyboard.capturing(window)
        {
            self.stop_capture();
        }
        let colors = system_colors(current(cx));
        let tabs = self.tabs(colors, cx);
        super::panel().p_2().gap(px(4.))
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
                if event.keystroke.key == "escape"
                {
                    cx.stop_propagation();
                    if !event.is_held && !event.keystroke.modifiers.modified()
                    {
                        view.escape(window, cx);
                    }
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
            .child(div().w_full().flex_none().flex().flex_wrap().items_center().gap_2()
                .child(super::heading("preferences-title", "환경설정".into()))
                .child(div().min_w(px(260.)).flex_1().child(tabs)))
            .child(div().id("preferences-body").accessibility_id("preferences-body")
                .role(Role::TabPanel).aria_label(self.active_tab_title())
                .w_full().min_h_0().flex_1().overflow_y_scroll().track_scroll(&self.body_scroll)
                .child(self.content(window.scale_factor(), colors, cx)))
            .child(self.footer(colors, cx))
    }
}

/// @brief 설정값을 글자와 UI Automation의 체크 상태로 함께 보여준다.
fn toggle(id: impl Into<gpui::SharedString>, title: &'static str, checked: bool, order: isize, colors: Option<SystemColors>) -> gpui::Stateful<Div>
{
    let state = if checked {gpui::accesskit::Toggled::True} else {gpui::accesskit::Toggled::False};
    accessibility::system_frame(id, title, order, colors, false).role(Role::CheckBox).aria_toggled(state)
        .child(format!("{}  {title}", if checked {"✓"} else {"□"}))
}

/// @brief 배치만 저장하면 검색을 유지하고 키를 되돌려도 이전 동작을 재사용하지 않는다.
#[test]
fn shortcut_generation_changes_only_on_a_new_mapping()
{
    let original = Applied::default();
    let mut layout = original.layout;
    layout.design_reversed = !layout.design_reversed;
    let moved = original.updated(original.settings, layout);
    assert_eq!(original.shortcut_generation, moved.shortcut_generation);
    let mut draft = moved.settings;
    draft.shortcuts.rename = 5;
    let changed = moved.updated(draft, layout);
    assert_ne!(changed.shortcut_generation, moved.shortcut_generation);
    let restored = changed.updated(original.settings, layout);
    assert_ne!(restored.shortcut_generation, moved.shortcut_generation);
    assert_ne!(restored.shortcut_generation, changed.shortcut_generation);
}
