//! @brief 기존 객체 이름과 입력 중인 실제 문자열을 편집 명령에 묶어 확인한다.

use super::{Context, NameEdit, Workspace, object_kind};
use crate::workspace::input_review::{Comparison, DesignDraft, Editor, Owner};

impl NameEdit
{
    /// @brief 임시 표시는 기존에 저장된 이름과 구별하고 새 이름은 입력한 대로 표시한다.
    pub(super) fn comparison(&self, name: &str) -> Comparison
    {
        let kind = object_kind(self.kind).map_or("객체", |(_, label)| label);
        (format!("{kind} 이름"), previous_name(&self.label, self.temporary), name.to_owned())
    }

    /// @brief 기판과 도체 및 이름 목록에서 연 편집 모두 같은 이름 원문을 비교한다.
    pub(in crate::workspace) fn review_input(&self, cx: &Context<Workspace>) -> Option<DesignDraft>
    {
        let field = self.name.read(cx);
        let composing = field.committed_value().is_none();
        if self.label == field.value() && !composing && !self.applied
        {
            return None;
        }
        let row = self.comparison(field.value());
        Some(DesignDraft
        {
            owner: Owner { editor: Editor::ObjectName, object: self.id, command: self.command, revision: self.revision },
            title: row.0.clone(),
            comparisons: vec![row],
            focus: if self.applied
            {
                self.apply_focus.clone()
            }
            else
            {
                field.focus.clone()
            },
            composing,
            applied: self.applied,
        })
    }
}

/// @brief 기본 표시와 같은 문자열을 실제 이름으로 저장한 경우도 이름 상태를 기준으로 구별한다.
pub(super) fn previous_name(label: &str, temporary: bool) -> String
{
    if temporary
    {
        format!("이름 미지정 · 임시 표시 {label}")
    }
    else
    {
        label.to_owned()
    }
}
