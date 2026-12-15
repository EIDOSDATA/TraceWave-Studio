//! @brief 명시 표본의 입력란 안에서만 행과 페이지를 키보드로 이동한다.

use super::{EDIT_PAGE_ROWS, Workspace};
use gpui::{Context, KeyDownEvent, Keystroke, Window};

#[cfg(test)]
mod tests;

/// @brief 이동 키가 아니면 처리하지 않고 목록 경계에서는 첫 행이나 마지막 행에 머문다.
fn destination(stroke: &Keystroke, index: usize, count: usize) -> Option<usize>
{
    if stroke.modifiers.modified() || index >= count
    {
        return None;
    }
    match stroke.key.as_str()
    {
        "up" => Some(index.saturating_sub(1)),
        "down" => Some((index + 1).min(count - 1)),
        "pageup" => Some(index.saturating_sub(EDIT_PAGE_ROWS)),
        "pagedown" => Some(index.saturating_add(EDIT_PAGE_ROWS).min(count - 1)),
        _ => None,
    }
}

impl Workspace
{
    /// @brief 이동만으로 적용 오류를 지우지 않고 편집 중인 표본의 원문을 그대로 넘긴다.
    pub(super) fn navigate_sample(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(band) = self.target_band.as_mut() else
        {
            return;
        };
        let Some(samples) = band.draft.as_mut().and_then(|draft| draft.samples_mut()) else
        {
            return;
        };
        let Some(index) = samples.selected else
        {
            return;
        };
        let entry = samples.entry.read(cx);
        if !entry.focus.is_focused(window) || entry.committed_value().is_none()
        {
            return;
        }
        let Some(next) = destination(&event.keystroke, index, samples.lines.len()) else
        {
            return;
        };
        cx.stop_propagation();
        if next == index
        {
            return;
        }
        if let Err(error) = samples.select(next, window, cx)
        {
            band.edit_error = Some(error.to_string());
        }
        cx.notify();
    }
}
