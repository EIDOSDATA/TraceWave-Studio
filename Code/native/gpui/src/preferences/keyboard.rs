//! @brief 본창·명령 찾기가 공유하는 키 규칙과 설정 창의 입력 상태를 관리한다.

use gpui::{Context, Keystroke, Window};
use tracewave_core::DesktopShortcuts;

use super::{PreferencesView, Section};
pub(super) use controls::Controls;

mod controls;
mod feedback;
mod layout;
mod search;

#[cfg(test)]
mod tests;

/// @brief 본창과 설정 창에서 같은 단축키 정의를 사용한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

    /// @brief 같은 고유 이름으로 검색·화면·충돌 사유를 표시한다.
    fn info(self) -> (&'static str, &'static str, &'static str)
    {
        match self
        {
            Self::Palette => ("preferences-shortcut-palette", "명령 찾기", "본창"),
            Self::Region => ("preferences-shortcut-region", "영역 간 이동", "본창 · Shift를 함께 누르면 이전 영역"),
            Self::Rename => ("preferences-shortcut-rename", "선택 객체 이름 변경", "선택·이름 목록 · 텍스트 입력 밖"),
            Self::Cancel => ("preferences-shortcut-cancel", "도구 또는 입력 취소", "활성 도구 또는 입력"),
            Self::Tab => ("preferences-shortcut-tab", "다음 또는 이전 항목", "창의 컨트롤"),
            Self::Save => ("preferences-shortcut-save", "현재 작업의 개정 저장", "프로젝트"),
        }
    }

    /// @brief 표에 표시한 짧은 사용 위치도 원래 설명과 함께 검색할 수 있게 한다.
    fn context_label(self) -> &'static str
    {
        match self
        {
            Self::Region => "본창 · Shift로 역순",
            Self::Rename => "선택·이름 목록\n텍스트 입력 밖",
            _ => self.info().2,
        }
    }

    /// @brief 고정 동작을 변경 가능한 단축키와 구분한다.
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

    /// @brief 선택한 키 하나만 바꾼 사본을 반환한다.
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

    /// @brief 명령 찾기와 주 작업대에 표시하는 단축키도 이 값을 사용한다.
    pub(crate) fn shortcut(self, keys: DesktopShortcuts) -> String
    {
        match self
        {
            Self::Palette if keys.palette == 0 => "Ctrl+Shift+P".to_owned(),
            Self::Palette => format!("F{}", keys.palette),
            Self::Region => format!("F{}", keys.region),
            Self::Rename => format!("F{}", keys.rename),
            Self::Cancel => "Esc".to_owned(),
            Self::Tab => "Tab, Shift+Tab".to_owned(),
            Self::Save => "Ctrl+S".to_owned(),
        }
    }

    /// @brief 본창에서는 반대 방향의 영역 이동에만 Shift를 추가할 수 있다.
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

/// @brief 명령 찾기 기본 조합에 다른 시스템 조합을 허용하지 않는다.
fn palette_default(stroke: &Keystroke) -> bool
{
    stroke.key == "p" && stroke.modifiers.control && stroke.modifiers.shift
        && !stroke.modifiers.alt && !stroke.modifiers.platform
}

/// @brief 영역 이동 역순과 단축키 지정의 허용 조건을 구별한다.
fn function(stroke: &Keystroke, allow_shift: bool) -> Option<u8>
{
    if stroke.modifiers.control || stroke.modifiers.alt || stroke.modifiers.platform || stroke.modifiers.shift && !allow_shift
    {
        return None;
    }
    match stroke.key.as_bytes()
    {
        [b'f', key @ b'2'..=b'9'] => Some(*key - b'0'),
        _ => None,
    }
}

/// @brief 명령별 실제 지정 규칙에 맞춰 예약 키를 걸러낸다.
fn candidate(command: Command, stroke: &Keystroke) -> Option<u8>
{
    if command == Command::Palette && palette_default(stroke)
    {
        return Some(0);
    }
    command.number(DesktopShortcuts::default())?;
    function(stroke, false)
}

/// @brief 실제 충돌 상대를 검색 범위와 관계없이 모든 변경 가능한 명령에서 찾는다.
fn owner(command: Command, keys: DesktopShortcuts, key: u8) -> Option<Command>
{
    Command::ALL.into_iter().find(|other| *other != command && other.number(keys) == Some(key))
}

impl PreferencesView
{
    /// @brief 조합 중이거나 검색 범위에서 사라진 명령은 바로 바꾸지 않는다.
    fn selected_key(&self, cx: &Context<Self>) -> Option<Command>
    {
        let query = self.shortcut_query.read(cx).committed_value()?;
        let command = self.shortcut_selection;
        let saved = self.saved?.shortcuts;
        if self.section != Section::Keyboard || self.writing || command.number(self.draft.shortcuts).is_none()
            || !search::matches(command, self.keyboard.scope, query, self.draft.shortcuts, saved)
        {
            return None;
        }
        Some(command)
    }

    /// @brief 조합 키를 제외한 첫 입력만 처리한다. Esc는 대기 상태만 해제한다.
    pub(super) fn capture_key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>)
    {
        if matches!(stroke.key.as_str(), "shift" | "control" | "ctrl" | "alt" | "meta" | "super")
        {
            return;
        }
        self.stop_capture();
        let Some(command) = self.selected_key(cx) else
        {
            self.shortcut_query.read(cx).focus.clone().focus(window, cx);
            cx.notify();
            return;
        };
        if stroke.key != "escape"
        {
            if let Some(key) = candidate(command, stroke)
            {
                self.set_shortcut(command, key, cx);
            }
            else
            {
                let message = if command == Command::Palette
                {
                    "F2부터 F9 또는 Ctrl+Shift+P를 선택하세요."
                }
                else
                {
                    "F2부터 F9 중 다른 키를 선택하세요."
                };
                self.keyboard.rejection = Some(feedback::Rejection::Invalid(message.to_owned()));
            }
        }
        self.focus_after_change(window, cx);
    }

    /// @brief 키가 바뀌어 검색에서 사라지면 기존 검색어와 입력란으로 돌아간다.
    fn focus_after_change(&self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.selected_key(cx).is_some()
        {
            self.keyboard.focus_capture(window, cx);
        }
        else
        {
            self.shortcut_query.read(cx).focus.clone().focus(window, cx);
        }
        cx.notify();
    }

    /// @brief 재지정과 개별 복원 모두 코어 검증을 통과한 사본만 초안에 반영한다.
    fn set_shortcut(&mut self, command: Command, key: u8, cx: &mut Context<Self>)
    {
        if self.selected_key(cx) != Some(command)
        {
            return;
        }
        let current = self.draft.shortcuts;
        let keys = command.with_key(current, key);
        self.keyboard.clear_conflict();
        if let Err(error) = keys.validate()
        {
            self.keyboard.rejection = Some(match (&error, owner(command, current, key))
            {
                (tracewave_core::Error::Conflict(_), Some(owner)) =>
                {
                    feedback::Rejection::Occupied { command, owner, key }
                }
                _ => feedback::Rejection::Invalid(error.to_string()),
            });
            cx.notify();
            return;
        }
        self.edit(|draft| draft.shortcuts = keys, cx);
    }
}
