//! @brief 설계 입력의 편집 명령과 실제 변경값을 보존하고 다른 편집기에 결정을 넘기지 않는다.

mod rule_alert;
mod save;
mod table;
#[cfg(test)]
mod tests;

pub(super) use rule_alert::alert as rule_alert;
pub(super) use save::save_advice;
pub(super) use table::comparison_table;

use super::{Pane, Workspace};
use gpui::{Context, FocusHandle, Window};
use uuid::Uuid;

/// @brief 화면에서 확인한 기존 값과 초안의 순서 및 단위를 유지한다.
pub(super) type Comparison = (String, String, String);

/// @brief 설계와 해석 조건 편집의 적용 및 저장 경로를 구별한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Editor
{
    ObjectName,
    Drawing,
    GeometryProperties,
    RuleQuantity,
    PortConditions,
    PortExcitation,
    PortTerminals,
    PortRegion,
    SolverGrid,
    SolverField,
    SolverRadiation,
    SolverTermination,
    SolverLoss,
}

/// @brief 적용 도중 저장만 실패한 경우 원래 명령을 재실행하지 않는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Owner
{
    pub(super) editor: Editor,
    pub(super) object: Uuid,
    pub(super) command: Uuid,
    pub(super) revision: Uuid,
}

/// @brief 설계 화면의 실제 입력만 비교하고 조합 중인 편집기를 숨기지 않는다.
pub(super) struct DesignDraft
{
    pub(super) owner: Owner,
    pub(super) title: String,
    pub(super) comparisons: Vec<Comparison>,
    pub(super) focus: FocusHandle,
    pub(super) composing: bool,
    pub(super) applied: bool,
}

/// @brief 코어가 붙인 진단 번호만 분리하고 사용자가 입력한 일반 문장은 그대로 둔다.
pub(super) fn input_detail(error: &str) -> &str
{
    error.split_once(' ').filter(|(code, _)|
    {
        code.starts_with("E_") && code.bytes().all(|c| c.is_ascii_uppercase() || c == b'_' || c.is_ascii_digit())
    }).map_or(error, |(_, detail)| detail)
}

/// @brief 앞뒤 공백과 빈 입력도 사용자 값이므로 검토 전에 정규화하지 않는다.
pub(super) fn changed(title: &str, initial: &str, current: &str) -> Option<Comparison>
{
    (initial != current).then(|| (title.to_owned(), initial.to_owned(), current.to_owned()))
}

/// @brief 이탈 확인을 연 뒤 새로 편집한 값이나 이미 적용한 명령에는 이전 결정을 쓰지 않는다.
fn matches_review(
    original: Owner, expected: &[Comparison], owner: Owner, current: &[Comparison], composing: bool,
) -> bool
{
    !composing && original == owner && expected == current
}

impl Workspace
{
    /// @brief 실제로 열린 편집기에서만 읽고 다른 화면의 숨은 값을 임의로 적용하지 않는다.
    pub(super) fn design_review(&self, cx: &Context<Self>) -> Option<DesignDraft>
    {
        if matches!(self.pane, Pane::Problems | Pane::TargetBand)
        {
            return self.rule_quantity_review(cx);
        }
        if self.pane == Pane::Conditions
        {
            return self.conditions.as_ref()?.review_input(cx);
        }
        if self.pane != Pane::Design
        {
            return None;
        }
        if let Some(editor) = &self.object_name
        {
            return editor.review_input(cx);
        }
        if let Some(draft) = &self.geometry_draft
        {
            return draft.review_input(&self.drawing, cx);
        }
        if let Some(properties) = &self.geometry_properties
        {
            return properties.review_input(cx);
        }
        self.port_view.as_ref()?.review_input(cx)
    }

    /// @brief 패널을 옮겨도 현재 개정에서 실제 적용한 변경만 저장 대상으로 확인한다.
    pub(super) fn applied_review(&self) -> Option<(String, Vec<Comparison>, Option<String>)>
    {
        if let Some(change) = &self.pending_name
            && let Some(review) = change.review(self.project.saved_revision(), self.project.head())
        {
            return Some(review);
        }
        if let Some(change) = self.pending_port.as_ref().filter(|change| change.current(&self.project))
        {
            return Some(change.review());
        }
        self.conditions.as_ref()?.applied_review(&self.project)
    }

    /// @brief 기존 편집기의 적용·저장과 취소 처리를 그대로 거쳐 선택 복원과 검증 규칙을 유지한다.
    pub(super) fn resolve_design_review(
        &mut self, owner: Owner, comparisons: &[Comparison], apply: bool, window: &mut Window, cx: &mut Context<Self>,
    ) -> Result<(), String>
    {
        let draft = self.design_review(cx).ok_or_else(|| "확인하던 설계 입력이 닫혔습니다.".to_owned())?;
        if !matches_review(owner, comparisons, draft.owner, &draft.comparisons, draft.composing)
        {
            return Err("확인 중 설계 입력이 달라졌습니다. 계속 편집으로 돌아가 새 입력을 확인하십시오.".to_owned());
        }
        if draft.applied && !apply
        {
            return Err("이미 적용된 개정은 초안으로 버릴 수 없습니다.".to_owned());
        }
        if apply && !draft.applied && owner.revision != self.project.head()
        {
            return Err("편집을 시작한 개정과 현재 개정이 다릅니다. 입력은 유지됩니다.".to_owned());
        }
        match (owner.editor, apply)
        {
            (Editor::ObjectName, true) => self.apply_object_name(owner.command, window, cx),
            (Editor::ObjectName, false) => self.cancel_object_name(owner.command, window, cx),
            (Editor::Drawing, true) => self.save_geometry_draft(window, cx),
            (Editor::Drawing, false) => self.close_geometry_draft(window, cx),
            (Editor::GeometryProperties, true) => self.save_geometry_properties(window, cx),
            (Editor::GeometryProperties, false) => self.close_geometry_properties(window, cx),
            (Editor::RuleQuantity, _) => return self.resolve_rule_quantity(apply, window, cx),
            (Editor::PortConditions | Editor::PortExcitation | Editor::PortTerminals | Editor::PortRegion, true) =>
            {
                return self.apply_reviewed_port(owner.editor, window, cx);
            }
            (Editor::PortConditions | Editor::PortExcitation | Editor::PortTerminals | Editor::PortRegion, false) => self.discard_port_editor(window, cx),
            (Editor::SolverGrid, true) => return self.apply_reviewed_grid(window, cx),
            (Editor::SolverGrid, false) => self.discard_grid_draft(window, cx),
            (Editor::SolverField, true) => return self.apply_reviewed_field(window, cx),
            (Editor::SolverField, false) => self.discard_field_draft(window, cx),
            (Editor::SolverRadiation, true) => return self.apply_reviewed_radiation(window, cx),
            (Editor::SolverRadiation, false) => self.discard_radiation_draft(window, cx),
            (Editor::SolverTermination, true) => return self.apply_reviewed_termination(window, cx),
            (Editor::SolverTermination, false) => self.discard_termination_draft(window, cx),
            (Editor::SolverLoss, true) => return self.apply_reviewed_loss(window, cx),
            (Editor::SolverLoss, false) => self.discard_loss_draft(window, cx),
        }
        if let Some(issue) = self.object_name.as_ref().and_then(|editor| editor.name_issue(cx))
        {
            return Err(issue.to_owned());
        }
        if self.object_name.is_some() || self.geometry_draft.is_some() || self.geometry_properties.is_some()
        {
            return Err(self.error.clone().unwrap_or_else(|| "설계 편집을 완료하지 못했습니다. 입력을 확인하십시오.".to_owned()));
        }
        Ok(())
    }
}
