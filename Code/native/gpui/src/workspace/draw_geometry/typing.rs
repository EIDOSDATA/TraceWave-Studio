//! @brief 새 선과 원호를 그리는 도중 도면에서 누른 첫 숫자를 다음 점의 X 입력란에 이어 쓴다.

use super::Workspace;
use gpui::{Context, KeyDownEvent, Window};

#[cfg(test)]
mod tests;

/// @brief 실제 키보드 배열이 만든 문자만 사용하고 조합 키, 단축키와 자동 반복은 가로채지 않는다.
fn coordinate_key(event: &KeyDownEvent) -> Option<char>
{
    let stroke = &event.keystroke;
    let modifiers = stroke.modifiers;
    if event.is_held || event.prefer_character_input || modifiers.control || modifiers.alt
        || modifiers.platform || modifiers.function
    {
        return None;
    }
    let text = match stroke.key_char.as_deref()
    {
        Some(value) => value,
        None if !modifiers.shift => stroke.key.as_str(),
        None => return None,
    };
    match text.as_bytes()
    {
        [digit @ (b'0'..=b'9' | b'+' | b'-' | b'.')] => Some(char::from(*digit)),
        _ => None,
    }
}

/// @brief 부분 입력이나 표시 단위를 다시 해석하지 않는다. 한글 조합 중인 입력란은 그대로 둔다.
fn append_coordinate(current: Option<&str>, key: char) -> Option<String>
{
    let mut next = current?.to_owned();
    next.push(key);
    Some(next)
}

impl Workspace
{
    /// @brief 도면의 키 안내와 실제 명령에 같은 초안·개정·입력 가능 조건을 적용한다.
    pub(in crate::workspace) fn can_type_geometry_coordinate(&self) -> bool
    {
        self.target_departure.is_none() && !self.board_edit.is_dragging()
            && self.geometry_draft.as_ref().is_some_and(|draft|
            {
                draft.can_input_point() && draft.revision == self.project.head()
            })
    }

    /// @brief 도면 초점을 확인한 호출자가 넘긴 첫 글자를 한 번만 넣고 이후 편집은 기존 입력란에 맡긴다.
    pub(in crate::workspace) fn type_geometry_coordinate(
        &mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>,
    ) -> bool
    {
        let Some(key) = coordinate_key(event) else
        {
            return false;
        };
        if !self.can_type_geometry_coordinate()
        {
            return false;
        }
        let Some(draft) = self.geometry_draft.as_ref() else
        {
            return false;
        };
        let Some(next) = append_coordinate(draft.x.read(cx).committed_value(), key) else
        {
            return false;
        };
        draft.x.update(cx, |note, cx| note.replace_value(&next, cx));
        self.board_edit.cancel_pending_click();
        self.clear_drawing_cursor(cx);
        self.focus_geometry_coordinates(window, cx);
        true
    }
}
