//! @brief 도체의 직접 편집값을 단위와 함께 비교하고 문제 위치에서 연 편집도 같은 방식으로 보호한다.

use super::{Context, GeometryProperties, Workspace};
use crate::workspace::input_review::{DesignDraft, Editor, Owner, changed};

impl GeometryProperties
{
    /// @brief 편집 순서대로 변경된 필드만 모으고 한글 조합과 원문 확인 화면의 초점을 보존한다.
    pub(in crate::workspace) fn review_input(&self, cx: &Context<Workspace>) -> Option<DesignDraft>
    {
        let mut comparisons = Vec::new();
        let mut changed_focus = None;
        let mut composition = None;
        for field in &self.fields
        {
            let note = field.note.read(cx);
            if note.committed_value().is_none()
            {
                composition.get_or_insert_with(|| note.focus.clone());
            }
            if let Some(row) = changed(&field.title, &field.initial, note.value())
            {
                changed_focus.get_or_insert_with(|| note.focus.clone());
                comparisons.push(row);
            }
        }
        if comparisons.is_empty() && composition.is_none() && !self.stage.applied()
        {
            return None;
        }
        let composing = composition.is_some();
        let focus = if let Some(source) = &self.source
        {
            source.return_focus()
        }
        else if self.stage.applied()
        {
            self.apply_focus.handle()
        }
        else
        {
            composition.or(changed_focus).unwrap_or_else(|| self.source_entry.handle())
        };
        Some(DesignDraft
        {
            owner: Owner
            {
                editor: Editor::GeometryProperties,
                object: self.geometry,
                command: self.command,
                revision: self.revision,
            },
            title: format!("도체 속성 · {}", self.caption),
            comparisons,
            focus,
            composing,
            applied: self.stage.applied(),
        })
    }
}
