//! @brief 급전 좌표의 변경 원문을 비교하고 거절 당시의 입력에만 진단을 표시한다.

use super::{COORDINATES, Context, Error, RegionDraft, Uuid, Window, Workspace};
use super::super::edit::{departure::review, feedback::path};
use crate::workspace::input_review::{DesignDraft, Editor, Owner};

/// @brief 한 축의 형식 오류와 두 점이 겹친 오류의 유효 범위를 구분한다.
pub(super) struct Rejected
{
    pub(super) pair: bool,
    pub(super) index: usize,
    pub(super) values: [Option<String>; COORDINATES.len()],
}

impl Rejected
{
    /// @brief 한 축의 오류는 다른 축을 고쳐도 유지하고 두 점의 오류는 좌표를 다시 입력하면 숨긴다.
    pub(super) fn matches(&self, current: [Option<&str>; COORDINATES.len()]) -> bool
    {
        self.values.iter().enumerate().all(|(index, value)|
        {
            (!self.pair && index != self.index) || value.as_deref() == current[index]
        })
    }
}

/// @brief 두 점이 같으면 직접 변경한 끝 좌표를 먼저 찾고 시작 좌표만 고쳤으면 그 축으로 돌아간다.
pub(super) fn changed_axis(changed: [bool; COORDINATES.len()]) -> Option<usize>
{
    (3..6).chain(0..3).find(|&index| changed[index])
}

impl RegionDraft
{
    /// @brief 현재 입력에 해당하는 경고만 편집 화면과 이탈 확인의 복귀 위치에 반영한다.
    pub(super) fn current_diagnostic(&self, cx: &Context<Workspace>) -> bool
    {
        self.rejected.as_ref().is_none_or(|rejected|
        {
            rejected.matches(self.coordinates.each_ref().map(|quantity| quantity.input()?.committed(cx).ok()))
        })
    }

    /// @brief 매개변수 참조의 자리를 유지하고 선택한 급전의 편집 가능 좌표만 비교한다.
    pub(in crate::workspace::port_view) fn review_input(&self, cx: &Context<Workspace>) -> Option<DesignDraft>
    {
        let fields = self.coordinates.iter().map(|quantity| quantity.input().map(|input| input.review_field(cx)));
        let issue = self.feedback.issue().filter(|_| self.current_diagnostic(cx));
        let (comparisons, focus, composing) = review(fields, issue)?;
        Some(DesignDraft
        {
            owner: Owner
            {
                editor: Editor::PortRegion,
                object: self.id,
                command: self.command,
                revision: self.revision,
            },
            title: format!("급전 영역 · {} · {}", self.name, self.id),
            comparisons,
            focus: focus.clone(),
            composing,
            applied: false,
        })
    }

    /// @brief 선택한 급전의 오류에만 초점을 연결하고 조합 중인 원문은 선택하지 않는다.
    pub(in crate::workspace::port_view) fn reject(
        &mut self, id: Uuid, error: &Error, window: &mut Window, cx: &mut Context<Workspace>,
    ) -> String
    {
        if self.id != id
        {
            return error.to_string();
        }
        self.renew_controls();
        let changed = self.coordinates.each_ref().map(|quantity|
        {
            quantity.input().is_some_and(|input| matches!(input.changed(cx), Ok(Some(_))))
        });
        let message = self.feedback.reject(id, error, changed_axis(changed), window, cx);
        self.rejected = self.feedback.issue().map(|index| Rejected
        {
            pair: path(error, id) == Some("excitation_box"),
            index,
            values: self.coordinates.each_ref().map(|quantity| Some(quantity.input()?.committed(cx).ok()?.to_owned())),
        });
        if let Some(index) = self.feedback.issue()
            && let Some(input) = self.coordinates[index].input()
            && input.committed(cx).is_ok()
        {
            input.render().update(cx, |note, cx| note.select_for_correction(window, cx));
        }
        message
    }
}
