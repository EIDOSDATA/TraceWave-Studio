//! @brief 포트 조건을 떠날 때 직접 입력한 원문과 복귀할 입력 칸을 함께 확인한다.

#[cfg(test)]
mod tests;

use super::{Context, Draft, Quantity, Workspace};
use crate::workspace::input_review::{Comparison, DesignDraft, Editor, Owner, changed};

/// @brief 수량의 표시 단위와 입력 초점을 실제 편집 칸에서 함께 읽는다.
struct Field<'a, F>
{
    title: &'a str,
    initial: &'a str,
    current: &'a str,
    composing: bool,
    focus: F,
}

/// @brief 참조 수량은 표에서 빼되 진단 순번은 유지하고 조합 중인 칸, 거절된 칸, 첫 변경 칸 순으로 복귀한다.
fn review<'a, F: Copy>(
    fields: impl IntoIterator<Item = Option<Field<'a, F>>>, issue: Option<usize>,
) -> Option<(Vec<Comparison>, F, bool)>
{
    let mut comparisons = Vec::new();
    let mut composing = None;
    let mut rejected = None;
    let mut first = None;
    for (index, field) in fields.into_iter().enumerate()
    {
        let Some(field) = field else
        {
            continue;
        };
        if field.composing
        {
            composing.get_or_insert(field.focus);
        }
        if issue == Some(index)
        {
            rejected = Some(field.focus);
        }
        if let Some(row) = changed(field.title, field.initial, field.current)
        {
            first.get_or_insert(field.focus);
            comparisons.push(row);
        }
    }
    if comparisons.is_empty() && composing.is_none()
    {
        return None;
    }
    Some((comparisons, composing.or(rejected).or(first)?, composing.is_some()))
}

impl Draft
{
    /// @brief 같은 이름의 포트도 ID와 편집 시작 개정 및 명령을 구별해 확인한다.
    pub(in crate::workspace::port_view) fn review_input(&self, cx: &Context<Workspace>) -> Option<DesignDraft>
    {
        let inputs = self.quantities.iter().map(Quantity::input).chain([Some(&self.reference_plane)]);
        let fields = inputs.map(|input|
        {
            let input = input?;
            let note = input.note.read(cx);
            Some(Field
            {
                title: &input.title,
                initial: &input.initial,
                current: note.value(),
                composing: note.committed_value().is_none(),
                focus: &note.focus,
            })
        });
        let (comparisons, focus, composing) = review(fields, self.feedback.issue())?;
        Some(DesignDraft
        {
            owner: Owner
            {
                editor: Editor::PortConditions,
                object: self.id,
                command: self.command,
                revision: self.revision,
            },
            title: format!("포트 조건 · {} · {}", self.name, self.id),
            comparisons,
            focus: focus.clone(),
            composing,
            applied: false,
        })
    }
}
