//! @brief 미적용 급전의 이름과 양단 도체를 저장값에 대조하고 최초 변경 또는 오류 위치로 돌아간다.

use super::{Context, TERMINALS, TerminalDraft, Uuid, Window, Workspace};
use super::super::edit::departure::{Field, review};
use crate::workspace::input_review::{Comparison, DesignDraft, Editor, Owner};

/// @brief 같은 이름의 도체도 식별자로 구분하며 미지정 상태를 임의의 후보로 채우지 않는다.
pub(super) fn description(id: Option<Uuid>, name: &str) -> String
{
    match id
    {
        Some(id) => format!("{name} · {id}"),
        None => "미정".to_owned(),
    }
}

/// @brief 새 급전에서 이름을 입력하지 않았거나 양단이 빠졌을 때 먼저 고칠 위치를 찾는다.
pub(super) fn rejected_field(
    name: Option<&str>, original: [Option<Uuid>; 2], terminals: [Option<Uuid>; 2],
) -> usize
{
    if name.is_some_and(|value| value.trim().is_empty())
    {
        return 0;
    }
    if name.is_some() && let Some(side) = terminals.iter().position(Option::is_none)
    {
        return side + 1;
    }
    if let Some(side) = (0..2).find(|side| original[*side] != terminals[*side])
    {
        return side + 1;
    }
    usize::from(name.is_none())
}

/// @brief 이름이 없는 기존 급전에서도 오류 순번은 이름·신호·반환 순서로 유지한다.
pub(super) fn compare<F: Copy>(
    name: Option<Field<'_, F>>, before: &[String; 2], after: &[String; 2], focus: [F; 2], issue: Option<usize>,
) -> Option<(Vec<Comparison>, F, bool)>
{
    let terminals = (0..2).map(|side|
    {
        Some(Field::choice(TERMINALS[side].1, &before[side], &after[side], focus[side]))
    });
    review(std::iter::once(name).chain(terminals), issue)
}

impl TerminalDraft
{
    /// @brief 포트의 실제 ID와 편집을 시작한 명령·개정에만 확인 결과를 연결한다.
    pub(in crate::workspace::port_view) fn review_input(&self, cx: &Context<Workspace>) -> Option<DesignDraft>
    {
        let format_side = |id| description(id, self.name(id));
        let before = self.original.map(format_side);
        let after = self.terminals.map(format_side);
        let handles = self.side_focus.each_ref().map(|side| side.handle());
        let name = self.new_name.as_ref().map(|input| input.review_field(cx));
        let (comparisons, focus, composing) = compare(name, &before, &after, handles.each_ref(), self.rejected)?;
        let title = if self.creating()
        {
            format!("새 집중 포트 · {}", self.port)
        }
        else
        {
            format!("급전 단자 · {} · {}", self.name, self.port)
        };
        Some(DesignDraft
        {
            owner: Owner
            {
                editor: Editor::PortTerminals,
                object: self.port,
                command: self.command,
                revision: self.revision,
            },
            title,
            comparisons,
            focus: focus.clone(),
            composing,
            applied: false,
        })
    }

    /// @brief 적용 실패 시 입력을 보존하고 확인창에서 돌아올 때도 같은 오류 위치를 사용한다.
    pub(in crate::workspace::port_view) fn reject(&mut self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.renew_controls();
        let name = self.new_name.as_ref().map(|name| name.committed(cx).unwrap_or_default());
        let index = rejected_field(name, self.original, self.terminals);
        self.rejected = Some(index);
        if let Some(side) = index.checked_sub(1)
        {
            self.side_focus[side].focus(window, cx);
        }
        else if let Some(name) = &self.new_name
        {
            name.focus(window, cx);
        }
    }
}
