//! @brief 사용자 단축키를 검색하고 현재 명령의 키를 바꾼다.

use gpui::{Context, Div, Keystroke, Role, Window, div, prelude::*, rgb};
use tracewave_core::DesktopShortcuts;

use super::{PreferencesView, SystemColors, section_title, toggle};
use super::accessibility::{system_control, system_frame, system_label};

/// @brief 본창과 설정 창에서 같은 단축키 정의를 사용한다.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Command
{
    Palette,
    Region,
    Rename,
    Cancel,
    Tab,
    Save,
}

impl Command
{
    const ALL: [Self; 6] = [Self::Palette, Self::Region, Self::Rename, Self::Cancel, Self::Tab, Self::Save];

    fn info(self) -> (&'static str, &'static str, &'static str)
    {
        match self
        {
            Self::Palette => ("palette", "명령 찾기", "본창"),
            Self::Region => ("region", "영역 간 이동", "본창 · Shift를 함께 누르면 이전 영역"),
            Self::Rename => ("rename", "선택 객체 이름 변경", "선택·이름 목록 · 텍스트 입력 밖"),
            Self::Cancel => ("cancel", "현재 도구 / 입력 취소", "활성 도구 또는 입력"),
            Self::Tab => ("tab", "다음 / 이전 컨트롤", "창의 컨트롤"),
            Self::Save => ("save", "현재 작업의 개정 저장", "프로젝트"),
        }
    }

    fn number(self, keys: DesktopShortcuts) -> Option<u8>
    {
        match self
        {
            Self::Palette => Some(keys.palette),
            Self::Region => Some(keys.region),
            Self::Rename => Some(keys.rename),
            _ => None,
        }
    }

    fn with_key(self, mut keys: DesktopShortcuts, key: u8) -> DesktopShortcuts
    {
        match self
        {
            Self::Palette => keys.palette = key,
            Self::Region => keys.region = key,
            Self::Rename => keys.rename = key,
            _ => {}
        }
        keys
    }

    pub(crate) fn shortcut(self, keys: DesktopShortcuts) -> String
    {
        match self
        {
            Self::Palette if keys.palette == 0 => "Ctrl+Shift+P".to_owned(),
            Self::Palette => format!("F{}", keys.palette),
            Self::Region => format!("F{}", keys.region),
            Self::Rename => format!("F{}", keys.rename),
            Self::Cancel => "Esc".to_owned(),
            Self::Tab => "Tab / Shift+Tab".to_owned(),
            Self::Save => "Ctrl+S".to_owned(),
        }
    }

    pub(crate) fn matches(self, keys: DesktopShortcuts, stroke: &Keystroke) -> bool
    {
        match self.number(keys)
        {
            Some(0) => palette_default(stroke),
            Some(key) => function(stroke, self == Self::Region) == Some(key),
            None => false,
        }
    }
}

fn palette_default(stroke: &Keystroke) -> bool
{
    stroke.key == "p" && stroke.modifiers.control && stroke.modifiers.shift
        && !stroke.modifiers.alt && !stroke.modifiers.platform
}

fn function(stroke: &Keystroke, allow_shift: bool) -> Option<u8>
{
    if stroke.modifiers.control || stroke.modifiers.alt || stroke.modifiers.platform || stroke.modifiers.shift && !allow_shift
    {
        return None;
    }
    stroke.key.strip_prefix('f')?.parse::<u8>().ok().filter(|key| (2..=9).contains(key))
}

impl PreferencesView
{
    /// @brief 포착 중인 키 하나를 소비하고 중복이나 예약 키는 적용 전에 표시한다.
    pub(super) fn capture_key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>)
    {
        if stroke.key == "escape"
        {
            self.finish_capture(window, cx);
            return;
        }
        if matches!(stroke.key.as_str(), "shift" | "control" | "ctrl" | "alt" | "meta" | "super")
        {
            return;
        }
        let key = if self.shortcut_selection == Command::Palette && palette_default(stroke)
        {
            Some(0)
        }
        else
        {
            function(stroke, false)
        };
        if let Some(key) = key
        {
            self.set_shortcut(key, cx);
        }
        else
        {
            self.status = Some(("F2부터 F9까지의 키를 지정할 수 있습니다. 명령 찾기는 Ctrl+Shift+P도 사용할 수 있습니다.".to_owned(), true));
        }
        self.finish_capture(window, cx);
    }

    fn set_shortcut(&mut self, key: u8, cx: &mut Context<Self>)
    {
        let keys = self.shortcut_selection.with_key(self.draft.shortcuts, key);
        if let Err(error) = keys.validate()
        {
            self.status = Some((error.to_string(), true));
            cx.notify();
            return;
        }
        self.edit(|draft| draft.shortcuts = keys, cx);
    }

    fn finish_capture(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.capturing_shortcut = false;
        self.capture_button.focus(window, cx);
        cx.notify();
    }

    pub(super) fn keyboard_content(&self, contents: Div, colors: Option<SystemColors>, cx: &mut Context<Self>) -> Div
    {
        let query = self.shortcut_query.read(cx).value().trim().to_lowercase();
        let keys = self.draft.shortcuts;
        let mut rows = div().id("preferences-shortcut-list").role(Role::Group).aria_label("명령과 단축키")
            .flex().flex_col().gap_1();
        let mut count = 0;
        for command in Command::ALL
        {
            let (id, title, scope) = command.info();
            let key = command.shortcut(keys);
            let mut search = format!("{title} {key} {scope}").to_lowercase();
            if command == Command::Region
            {
                search.push_str(&format!(" shift+{}", key.to_lowercase()));
            }
            if !query.split_whitespace().all(|term| search.contains(term))
            {
                continue;
            }
            let selected = self.shortcut_selection == command;
            let row = system_frame(format!("preferences-shortcut-{id}"), format!("{title} · {key} · {scope}"), 12 + count, colors, selected)
                .aria_selected(selected).when(colors.is_none() && selected, |row| row.bg(rgb(0xdceaf8)))
                .child(format!("{title} · {key} · {scope}"));
            rows = rows.child(row
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.shortcut_selection = command;
                    view.capturing_shortcut = false;
                    view.status = None;
                    cx.notify();
                })));
            count += 1;
        }
        let command = self.shortcut_selection;
        let (_, title, _) = command.info();
        contents
            .child(section_title("키보드"))
            .child(self.shortcut_query.clone())
            .child(rows.when(count == 0, |rows| rows.child(system_label("preferences-shortcut-empty", "일치하는 명령 없음".to_owned(), colors))))
            .child(system_label("preferences-shortcut-selection", format!("선택한 명령 · {title} · {}", command.shortcut(keys)), colors))
            .when(command.number(keys).is_some() && self.saved.is_some() && !self.writing, |contents| {
                contents.child(div().flex().flex_wrap().gap_2()
                    .child(system_control("preferences-key-capture", if self.capturing_shortcut {"새 키를 누르십시오 · Esc 취소"} else {"키 입력 받기"}, 20, colors, false)
                        .track_focus(&self.capture_button).on_click(cx.listener(|view, _, window, cx| {
                            view.capturing_shortcut = true;
                            view.status = None;
                            view.capture_button.focus(window, cx);
                            cx.notify();
                        })))
                    .child(system_control("preferences-key-restore", "선택 명령 기본값 복원", 21, colors, false).on_click(cx.listener(|view, _, _, cx| {
                        if let Some(key) = view.shortcut_selection.number(DesktopShortcuts::default())
                        {
                            view.set_shortcut(key, cx);
                        }
                    }))))
            })
            .child(toggle("preferences-hints", "작업 영역에 단축키 안내 표시", self.draft.keyboard_hints, 22, colors)
                .on_click(cx.listener(|view, _, _, cx| view.edit(|draft| draft.keyboard_hints = !draft.keyboard_hints, cx))))
    }
}
