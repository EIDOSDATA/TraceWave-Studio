//! @brief 독립 손실의 기록 여부와 실제 적용할 잔차를 이탈 전에 대조한다.

use super::{Context, LossDraft, RECORDING, Workspace};
use super::super::departure::return_target;
use crate::workspace::input_review::{Comparison, DesignDraft, Editor, Owner, changed};

#[cfg(test)]
mod tests;

/// @brief 변경한 첫 항목에 대응하는 입력 또는 선택 단추다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target
{
    Name,
    Recording(usize),
    Residual,
}

/// @brief 꺼진 입력과 실제 원문을 구별하고 상태 문구를 붙여 넣어도 이전 결정을 재사용하지 않는다.
fn residual_text(enabled: bool, value: &str) -> String
{
    if !enabled
    {
        return "해당 없음".to_owned();
    }
    if value == "해당 없음" || value == "빈 입력" || value.starts_with("입력 원문")
    {
        return format!("입력 원문 「{value}」");
    }
    value.to_owned()
}

/// @brief 새 이름, 기록 여부, 활성 잔차 순서로 달라진 원문만 비교한다.
fn compare(
    initial_enabled: bool, initial_residual: &str, name: &str, enabled: bool, residual: &str,
) -> (Vec<Comparison>, Option<Target>)
{
    let mut rows = Vec::new();
    let mut first = None;
    if let Some(row) = changed("새 조건 이름", "", name)
    {
        first = Some(Target::Name);
        rows.push(row);
    }
    let previous = usize::from(initial_enabled);
    let selected = usize::from(enabled);
    if let Some(row) = changed("독립 손실 기록", RECORDING[previous].1, RECORDING[selected].1)
    {
        first.get_or_insert(Target::Recording(selected));
        rows.push(row);
    }
    let before = residual_text(initial_enabled, initial_residual);
    let after = residual_text(enabled, residual);
    if before != after
    {
        first.get_or_insert(Target::Residual);
        rows.push(("최대 상대 잔차".to_owned(), before, after));
    }
    (rows, first)
}

impl LossDraft
{
    /// @brief 실제 편집 명령과 기준 개정에 변경표를 연결하고 첫 변경 또는 오류 입력으로 복귀한다.
    pub(in crate::workspace::solver_conditions) fn review_input(&self, cx: &Context<Workspace>) -> Option<DesignDraft>
    {
        let name = self.name.read(cx);
        let residual = self.residual.read(cx);
        let (comparisons, first) = compare(
            self.initial_enabled, &self.initial_residual, name.value(), self.enabled, residual.value(),
        );
        let composing = if name.committed_value().is_none()
        {
            Some(name.focus.clone())
        }
        else if self.enabled && residual.committed_value().is_none()
        {
            Some(residual.focus.clone())
        }
        else
        {
            None
        };
        let first_focus = first.map(|target| match target
        {
            Target::Name => name.focus.clone(),
            Target::Recording(index) => self.options[index].handle(),
            Target::Residual => residual.focus.clone(),
        });
        let focus = return_target(composing.clone(), self.rejected.as_ref(), &comparisons, first_focus)?;
        Some(DesignDraft
        {
            owner: Owner
            {
                editor: Editor::SolverLoss,
                object: self.source,
                command: self.command,
                revision: self.revision,
            },
            title: format!("새 독립 손실 조건 · 기준 {} · {}", self.source_name, self.source),
            comparisons,
            focus,
            composing: composing.is_some(),
            applied: false,
        })
    }
}
