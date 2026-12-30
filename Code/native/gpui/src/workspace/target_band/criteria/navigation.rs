//! @brief 성능 기준마다 선택한 방식 하나를 탭 순서에 두고 방향키는 같은 지표 안에서만 처리한다.

use super::{BandDraft, CriterionDraft, Mode, Workspace};
use gpui::{Context, Keystroke, Window};

#[cfg(test)]
mod tests;

/// @brief 방향키는 방식 선택에 머물고 단추 실행은 수치 입력까지 이어진다.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Selection
{
    Arrow,
    Activate,
}

impl Mode
{
    pub(super) const ORDER: [Self; 3] = [Self::Absent, Self::Missing, Self::Value];

    /// @brief 지표별 라디오 단추와 탭 순서가 공유하는 위치를 돌려준다.
    pub(super) fn index(self) -> usize
    {
        match self
        {
            Self::Absent => 0,
            Self::Missing => 1,
            Self::Value => 2,
        }
    }

    /// @brief 보조 키를 누르지 않은 네 방향키만 처리하고 양 끝에서 반대쪽으로 이어 간다.
    pub(super) fn adjacent(self, stroke: &Keystroke) -> Option<Self>
    {
        if stroke.modifiers.modified()
        {
            return None;
        }
        let count = Self::ORDER.len();
        let offset = match stroke.key.as_str()
        {
            "left" | "up" => count - 1,
            "right" | "down" => 1,
            _ => return None,
        };
        Some(Self::ORDER[(self.index() + offset) % count])
    }
}

impl CriterionDraft
{
    /// @brief 명시적으로 추적하는 초점 핸들의 탭 정지 여부를 바꿔 기존 스크롤 구독을 유지한다.
    fn select(&mut self, mode: Mode)
    {
        self.mode = mode;
        for (position, handle) in self.choices.iter_mut().enumerate()
        {
            *handle = handle.clone().tab_stop(position == mode.index());
        }
    }
}

impl Workspace
{
    /// @brief 포인터와 키보드가 같은 초안을 사용하고 조합 중인 입력을 지우지 않도록 한다.
    pub(super) fn set_criterion_mode(
        &mut self, index: usize, mode: Mode, selection: Selection, window: &mut Window, cx: &mut Context<Self>,
    )
    {
        let Some(band) = &mut self.target_band else
        {
            return;
        };
        let Some(criteria) = band.draft.as_mut().and_then(BandDraft::criteria_mut) else
        {
            return;
        };
        let draft = &mut criteria.metrics[index];
        if draft.mode == Mode::Value && draft.input.read(cx).committed_value().is_none()
        {
            criteria.rejected_metric = Some(index);
            band.edit_error = Some("한계의 입력 조합을 마친 뒤 지정 방식을 바꾸십시오.".to_owned());
            draft.input.read(cx).focus.clone().focus(window, cx);
            cx.notify();
            return;
        }
        if draft.mode != mode
        {
            draft.select(mode);
            // 다른 지표의 방식을 바꿔도 거절된 한계와 오류는 여전히 유효하다.
            if criteria.rejected_metric == Some(index)
            {
                criteria.rejected_metric = None;
                band.edit_error = None;
            }
        }
        if mode == Mode::Value && selection == Selection::Activate
        {
            draft.input.read(cx).focus.clone().focus(window, cx);
        }
        else
        {
            draft.choices[mode.index()].focus(window, cx);
        }
        cx.notify();
    }
}
