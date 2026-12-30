//! @brief 해석 조건의 입력 초안, 적용한 새 조건과 저장된 기준 조건을 구별한다.

use super::{ConditionsView, Workspace};
use crate::workspace::input_review::{Comparison, DesignDraft};
use gpui::{Context, Window};
use tracewave_core::Project;
use uuid::Uuid;

/// @brief 적용한 입력은 편집기가 닫힌 뒤에도 새 조건 ID로만 다시 확인한다.
pub(super) struct AppliedInput
{
    condition: Uuid,
    rows: Vec<Comparison>,
}

impl AppliedInput
{
    /// @brief 새 조건의 ID가 되는 명령과 당시 입력을 묶는다.
    pub(super) fn new(draft: DesignDraft) -> Self
    {
        Self { condition: draft.owner.command, rows: draft.comparisons }
    }

    /// @brief 저장됐거나 다른 조건으로 바뀐 경우 이전 편집의 저장 확인을 열지 않는다.
    fn current(&self, pending: Option<(Uuid, Uuid)>, head: Uuid, saved: Uuid) -> bool
    {
        head != saved && pending == Some((self.condition, head))
    }
}

/// @brief 단일 수량을 거절한 경우 이름 등 다른 입력을 고쳐도 같은 진단과 초점을 유지한다.
pub(super) struct RejectedInput<T>
{
    field: Option<&'static str>,
    rows: Vec<Comparison>,
    focus: T,
}

impl<T> RejectedInput<T>
{
    /// @brief 편집기에서 직접 처리하는 단일 입력만 분리하고 복합 오류는 전체 초안에 묶는다.
    pub(super) fn new(rows: Vec<Comparison>, focus: T, field: Option<&'static str>) -> Self
    {
        Self { field, rows, focus }
    }

    /// @brief 오직 원인 항목의 원래 값과 현재 입력 원문이 일치할 때 진단과 복귀 위치를 함께 제공한다.
    pub(super) fn current(&self, rows: &[Comparison]) -> Option<&T>
    {
        let matches = if let Some(title) = self.field
        {
            self.rows.iter().find(|row| row.0 == title) == rows.iter().find(|row| row.0 == title)
        }
        else
        {
            self.rows.as_slice() == rows
        };
        matches.then_some(&self.focus)
    }

    /// @brief 경계·국부 규칙 등 복합 설정을 바꾸면 해당 설정의 이전 진단만 해제한다.
    pub(super) fn clear_group(error: &mut Option<String>, rejected: &mut Option<Self>)
    {
        if rejected.as_ref().is_none_or(|issue| issue.field.is_none())
        {
            *error = None;
            *rejected = None;
        }
    }
}

/// @brief 한글 조합, 현재 오류, 최초 변경 순으로 입력 위치를 정한다.
pub(super) fn input_target<T: Clone>(composing: Option<T>, rejected: Option<&T>, first: Option<T>) -> Option<T>
{
    if composing.is_some() || first.is_none()
    {
        return composing;
    }
    rejected.cloned().or(first)
}

/// @brief 조합 중인 입력을 보호하고 같은 원문이 거절됐을 때만 오류 위치를 우선한다.
pub(super) fn return_target<T: Clone>(
    composing: Option<T>, rejected: Option<&(Vec<Comparison>, T)>, rows: &[Comparison], first: Option<T>,
) -> Option<T>
{
    let current = rejected.filter(|(previous, _)| previous.as_slice() == rows).map(|(_, focus)| focus);
    input_target(composing, current, first)
}

impl ConditionsView
{
    /// @brief 프로젝트 밖에서 적용하는 명령도 열려 있는 해석 조건 초안을 보호한다.
    pub(in crate::workspace) fn editing_conditions(&self) -> bool
    {
        self.grid_draft.is_some() || self.field_draft.is_some() || self.radiation_draft.is_some()
            || self.termination_draft.is_some() || self.loss_draft.is_some()
    }

    /// @brief 변경이 없는 양식을 떠날 때 이전 기준 조건으로 만든 편집기를 남기지 않는다.
    pub(in crate::workspace) fn leave_unchanged(&mut self, cx: &Context<Workspace>)
    {
        if self.editing_conditions() && self.review_input(cx).is_none()
        {
            self.grid_draft = None;
            self.field_draft = None;
            self.radiation_draft = None;
            self.termination_draft = None;
            self.loss_draft = None;
            self.error = None;
        }
    }

    /// @brief 현재 입력한 값만 확인한다.
    pub(in crate::workspace) fn review_input(&self, cx: &Context<Workspace>) -> Option<DesignDraft>
    {
        if let Some(draft) = &self.grid_draft
        {
            return draft.review_input(cx);
        }
        if let Some(draft) = &self.field_draft
        {
            return draft.review_input(cx);
        }
        if let Some(draft) = &self.radiation_draft
        {
            return draft.review_input(cx);
        }
        if let Some(draft) = &self.termination_draft
        {
            return draft.review_input(cx);
        }
        self.loss_draft.as_ref()?.review_input(cx)
    }

    /// @brief 조합 중 안내는 현재 입력이 있는 해석 조건 본문에 표시한다.
    pub(in crate::workspace) fn show_input_error(&mut self, message: String)
    {
        self.error = Some(message);
    }

    /// @brief 다른 작업 탭이나 도크에서도 저장 전 같은 조건과 같은 적용 개정을 표시한다.
    pub(in crate::workspace) fn applied_review(&self, project: &Project)
        -> Option<(String, Vec<Comparison>, Option<String>)>
    {
        let applied = self.applied_input.as_ref()?;
        if !applied.current(self.pending, project.head(), project.saved_revision())
        {
            return None;
        }
        Some((format!("새 해석 조건 · {}", applied.condition), applied.rows.clone(), None))
    }
}

impl Workspace
{
    /// @brief 격자 입력이 거절되면 요청한 이동은 보류하고 원래 편집기의 진단을 보존한다.
    pub(in crate::workspace) fn apply_reviewed_grid(&mut self, window: &mut Window, cx: &mut Context<Self>)
        -> Result<(), String>
    {
        self.apply_grid_draft(window, cx);
        if let Some(view) = &self.conditions && view.grid_draft.is_some()
        {
            let error = view.error.as_deref().unwrap_or("격자 조건의 입력을 확인하십시오.");
            return Err(super::grid_draft::feedback::guidance(error));
        }
        Ok(())
    }

    /// @brief 필드 조건이 거절되면 창을 닫지 않고 수정할 항목을 안내한다.
    pub(in crate::workspace) fn apply_reviewed_field(&mut self, window: &mut Window, cx: &mut Context<Self>)
        -> Result<(), String>
    {
        self.apply_field_draft(window, cx);
        if let Some(view) = &self.conditions && let Some(draft) = &view.field_draft
        {
            let error = view.error.as_deref().unwrap_or("필드 기록 조건의 입력을 확인하십시오.");
            return Err(draft.guidance(error));
        }
        Ok(())
    }

    /// @brief 방사 기록의 적용 실패는 해당 초안과 목적지를 보존한 채 표시한다.
    pub(in crate::workspace) fn apply_reviewed_radiation(&mut self, window: &mut Window, cx: &mut Context<Self>)
        -> Result<(), String>
    {
        self.apply_radiation_draft(window, cx);
        if let Some(view) = &self.conditions && view.radiation_draft.is_some()
        {
            let error = view.error.as_deref().unwrap_or("방사 기록 조건의 입력을 확인하십시오.");
            return Err(super::radiation_draft::guidance(error));
        }
        Ok(())
    }

    /// @brief 종료 조건은 적용을 마쳤을 때만 원래 요청한 화면으로 전환한다.
    pub(in crate::workspace) fn apply_reviewed_termination(&mut self, window: &mut Window, cx: &mut Context<Self>)
        -> Result<(), String>
    {
        self.apply_termination_draft(window, cx);
        if let Some(view) = &self.conditions && view.termination_draft.is_some()
        {
            let error = view.error.as_deref().unwrap_or("종료 조건의 입력을 확인하십시오.");
            return Err(super::termination::guidance(error));
        }
        Ok(())
    }

    /// @brief 독립 손실의 잔차와 방사 기록 진단을 이전 화면으로 돌아가기 전에 확인한다.
    pub(in crate::workspace) fn apply_reviewed_loss(&mut self, window: &mut Window, cx: &mut Context<Self>)
        -> Result<(), String>
    {
        self.apply_loss_draft(window, cx);
        if let Some(view) = &self.conditions && let Some(draft) = &view.loss_draft
        {
            let error = view.error.as_deref().unwrap_or("독립 손실 기록 조건의 입력을 확인하십시오.");
            return Err(draft.guidance(error));
        }
        Ok(())
    }
}

/// @brief 같은 조건 ID도 저장이 끝났거나 개정이 다르면 저장할 대상으로 표시하지 않는다.
#[test]
fn only_review_the_current_unsaved_condition()
{
    let [condition, previous, head, other] = [1, 2, 3, 4].map(Uuid::from_u128);
    let applied = AppliedInput { condition, rows: Vec::new() };
    assert!(applied.current(Some((condition, head)), head, previous));
    assert!(!applied.current(Some((condition, head)), head, head));
    assert!(!applied.current(Some((condition, previous)), head, previous));
    assert!(!applied.current(Some((other, head)), head, previous));
    assert!(!applied.current(None, head, previous));
}
