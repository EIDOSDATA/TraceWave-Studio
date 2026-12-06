//! @brief 사용자별 화면 크기, 단축키 안내와 입력 초점을 미리 설정한다.

use std::path::PathBuf;

use gpui::{App, Context, Div, Entity, FocusHandle, Global, Role, Subscription, Window, div, prelude::*, px, rgb};
use tracewave_core::DesktopPreferences;

use crate::note::Note;
use crate::recent_projects::settings_directory;
use crate::workspace::{control, label, named_control_frame, section_title};

mod keyboard;
pub(crate) use keyboard::Command as ShortcutCommand;

#[derive(Default)]
struct Applied(DesktopPreferences);

impl Global for Applied {}

/// @brief 창을 열기 전에 사용자의 마지막 적용값을 읽는다.
pub(super) fn initialize(cx: &mut App)
{
    let saved = settings_directory().and_then(|settings| DesktopPreferences::read(&settings).ok()).unwrap_or_default();
    cx.set_global(Applied(saved));
}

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
    writing: bool,
    display_focus: FocusHandle,
    section: Section,
    shortcut_query: Entity<Note>,
    shortcut_selection: ShortcutCommand,
    capturing_shortcut: bool,
    capture_button: FocusHandle,
    _observe_shortcut_query: Subscription,
    status: Option<(String,bool)>,
}

impl PreferencesView
{
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self
    {
        let directory = settings_directory();
        let read = directory.as_ref().ok_or_else(|| "사용자 상태 폴더를 찾을 수 없습니다.".to_owned())
            .and_then(|path| DesktopPreferences::read(path).map_err(|error| error.to_string()));
        let (saved, status) = match read
        {
            Ok(saved) => (Some(saved), None),
            Err(error) => (None, Some((error,true))),
        };
        let display_focus = cx.focus_handle().tab_index(1).tab_stop(true);
        display_focus.focus(window,cx);
        let shortcut_query = cx.new(|cx| Note::new("preferences-key-query", "명령 검색 · 이름 또는 단축키", cx).with_tab_index(10));
        let observe_shortcut_query = cx.observe(&shortcut_query, |_, _, cx| cx.notify());
        Self {
            directory, saved, draft: saved.unwrap_or_else(|| current(cx)), writing: false, display_focus,
            section: Section::Display, shortcut_query, shortcut_selection: ShortcutCommand::Palette,
            capturing_shortcut: false, capture_button: cx.focus_handle().tab_index(20).tab_stop(true),
            _observe_shortcut_query: observe_shortcut_query, status,
        }
    }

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
        if self.writing || self.draft == saved
        {
            return;
        }
        let path = directory.clone();
        let selected = self.draft;
        self.writing = true;
        self.status = Some(("환경설정 저장 중".to_owned(),false));
        cx.spawn(async move |entity, cx| {
            let outcome = cx.background_executor().spawn(async move { selected.apply(&path,saved) }).await;
            let _ = entity.update(cx, |view, cx| {
                view.writing = false;
                match outcome
                {
                    Ok(()) =>
                    {
                        view.saved = Some(selected);
                        view.status = Some(("환경설정을 적용했습니다.".to_owned(),false));
                        cx.set_global(Applied(selected));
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

    fn content(&self, scale_factor: f32, cx: &mut Context<Self>) -> Div
    {
        let contents = div().flex().flex_col().gap_3().w_full();
        match self.section
        {
            Section::Display => contents
                .child(section_title("글자와 컨트롤 크기"))
                .child(label("preferences-dpi",format!("현재 디스플레이 배율 {:.0}%",100. * scale_factor)))
                .child(toggle("preferences-large", "앱 글자와 컨트롤 125%", self.draft.larger_controls)
                    .on_click(cx.listener(|view, _, _, cx| view.edit(|draft| draft.larger_controls = !draft.larger_controls,cx)))),
            Section::Keyboard => self.keyboard_content(contents, cx),
            Section::Accessibility => contents
                .child(section_title("색상과 접근성"))
                .child(toggle("preferences-focus", "텍스트 입력의 초점 테두리 강조", self.draft.strong_input_focus)
                    .on_click(cx.listener(|view, _, _, cx| view.edit(|draft| draft.strong_input_focus = !draft.strong_input_focus,cx)))),
        }
    }
}

impl Render for PreferencesView
{
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement
    {
        scale(window,cx);
        let dirty = self.saved.is_some_and(|saved| saved != self.draft);
        let status = self.status.as_ref().map_or_else(|| {
            if dirty {"미적용 환경설정".to_owned()} else {"저장된 환경설정".to_owned()}
        }, |status| status.0.clone());
        let mut tabs = div().id("preferences-sections").role(Role::TabList).aria_label("환경설정 항목")
            .flex().flex_wrap().gap_2();
        for (index, (section,title,id)) in [
            (Section::Display,"화면 / 배치","preferences-display"),
            (Section::Keyboard,"키보드","preferences-keyboard"),
            (Section::Accessibility,"색상 / 접근성","preferences-accessibility"),
        ].into_iter().enumerate()
        {
            tabs = tabs.child(control(id,title,1 + index as isize).role(Role::Tab).aria_selected(self.section == section)
                .when(section == Section::Display, |tab| tab.track_focus(&self.display_focus))
                .when(self.section == section, |tab| tab.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.section = section;
                    view.capturing_shortcut = false;
                    cx.notify();
                })));
        }
        super::panel()
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                if view.capturing_shortcut && view.capture_button.is_focused(window)
                {
                    cx.stop_propagation();
                    view.capture_key(&event.keystroke, window, cx);
                }
                else if event.keystroke.key == "escape" && view.can_close()
                {
                    cx.stop_propagation();
                    window.remove_window();
                }
            }))
            .child(super::heading("preferences-title","환경설정 / 화면과 키보드".into()))
            .child(tabs)
            .child(div().id("preferences-body").w_full().min_h_0().flex_1().overflow_y_scroll()
                .child(self.content(window.scale_factor(),cx)))
            .child(div().id("preferences-status").accessibility_id("preferences-status")
                .role(if self.status.as_ref().is_some_and(|status| status.1) {Role::Alert} else {Role::Status})
                .aria_label(status.clone()).child(status))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("preferences-default","기본값",25)
                    .on_click(cx.listener(|view, _, _, cx| view.edit(|draft| *draft = DesktopPreferences::default(),cx))))
                .child(control("preferences-cancel",if dirty {"변경 취소"} else {"닫기"},26)
                    .on_click(cx.listener(|view, _, window, _| {
                        if view.can_close()
                        {
                            window.remove_window();
                        }
                    })))
                .child(control("preferences-apply","설정 적용",27)
                    .when(!dirty || self.writing, |button| button.text_color(rgb(0x627386)))
                    .on_click(cx.listener(|view, _, _, cx| view.apply(cx)))))
    }
}

/// @brief 설정값을 글자와 UI Automation의 체크 상태로 함께 보여준다.
fn toggle(id: &'static str, title: &'static str, checked: bool) -> gpui::Stateful<Div>
{
    let state = if checked {gpui::accesskit::Toggled::True} else {gpui::accesskit::Toggled::False};
    named_control_frame(id,title,4).role(Role::CheckBox).aria_toggled(state)
        .child(format!("{}  {title}", if checked {"✓"} else {"□"}))
}
