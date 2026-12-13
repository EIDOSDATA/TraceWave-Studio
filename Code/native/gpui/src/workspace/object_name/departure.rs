//! @brief 기존 객체 이름과 입력 중인 실제 문자열을 편집 명령에 묶어 확인한다.

use super::{Context, NameEdit, Workspace, object_kind};
use crate::workspace::input_review::{DesignDraft, Editor, Owner, changed};

impl NameEdit
{
    /// @brief 기판과 도체 및 이름 목록에서 연 편집 모두 같은 이름 원문을 비교한다.
    pub(in crate::workspace) fn review_input(&self, cx: &Context<Workspace>) -> Option<DesignDraft>
    {
        let field = self.name.read(cx);
        let composing = field.committed_value().is_none();
        let kind = object_kind(self.kind).map_or("객체", |(_, label)| label);
        let title = format!("{kind} 이름");
        let comparisons = changed(&title, &self.label, field.value()).into_iter().collect::<Vec<_>>();
        if comparisons.is_empty() && !composing && !self.applied
        {
            return None;
        }
        Some(DesignDraft
        {
            owner: Owner { editor: Editor::ObjectName, object: self.id, command: self.command, revision: self.revision },
            title,
            comparisons,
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
