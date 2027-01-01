//! @brief 표시 길이 단위를 하나의 탭 정지점으로 다룬다.

use super::{Context, NewProject, Studio, Window};
use gpui::Keystroke;
use tracewave_core::LengthDisplayUnit;

impl NewProject
{
    /// @brief 선택된 단위의 위치에서 한 단계씩 순환한다. 보조 키가 있는 조작은 그대로 둔다.
    pub(super) fn adjacent_unit(index: usize, stroke: &Keystroke) -> Option<usize>
    {
        if stroke.modifiers.modified()
        {
            return None;
        }
        let count = LengthDisplayUnit::CHOICES.len();
        match stroke.key.as_str()
        {
            "left" | "up" => Some((index + count - 1) % count),
            "right" | "down" => Some((index + 1) % count),
            _ => None,
        }
    }
}

impl Studio
{
    /// @brief 단추와 방향키 모두 기존 스크롤 연결을 유지하면서 다음 Tab의 복귀 위치도 갱신한다.
    pub(super) fn select_new_project_unit(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = &mut self.new_project
            && !draft.publishing && !self.choosing_project
        {
            draft.length_unit = LengthDisplayUnit::CHOICES[index];
            for (position, handle) in draft.unit_focus.iter_mut().enumerate()
            {
                *handle = handle.clone().tab_stop(position == index);
            }
            draft.unit_focus[index].focus(window, cx);
            cx.notify();
        }
    }
}
