//! @brief 종료 조건을 변경한 뒤 화면을 떠날 때 수치 원문과 복귀 위치를 보존한다.

use super::{Context, FIELDS, TerminationDraft, Workspace};
use super::super::departure::input_target;
use crate::workspace::input_review::{Comparison, DesignDraft, Editor, Owner, changed};

/// @brief 이름과 두 종료 기준을 편집 순서대로 비교하고 최초 변경 위치를 함께 반환한다.
fn compare(initial: &[String; FIELDS.len()], current: [&str; FIELDS.len()]) -> (Vec<Comparison>, Option<usize>)
{
    let mut rows = Vec::new();
    let mut first = None;
    for (index, (_, title, _, _)) in FIELDS.into_iter().enumerate()
    {
        if let Some(row) = changed(title, &initial[index], current[index])
        {
            first.get_or_insert(index);
            rows.push(row);
        }
    }
    (rows, first)
}

impl TerminationDraft
{
    /// @brief 같은 수치라도 표기나 공백을 바꿨다면 적용 전에 원래 입력과 함께 보여 준다.
    pub(in crate::workspace::solver_conditions) fn review_input(&self, cx: &Context<Workspace>) -> Option<DesignDraft>
    {
        let inputs = self.inputs.each_ref().map(|input| input.read(cx));
        let (comparisons, first) = compare(&self.initial, inputs.map(|input| input.value()));
        let composing = inputs.iter().find(|input| input.committed_value().is_none());
        if first.is_none() && composing.is_none()
        {
            return None;
        }
        let focus = input_target(
            composing.map(|input| input.focus.clone()), self.rejected.as_ref().and_then(|issue| issue.current(&comparisons)),
            first.map(|index| inputs[index].focus.clone()),
        )?;
        Some(DesignDraft
        {
            owner: Owner
            {
                editor: Editor::SolverTermination,
                object: self.source,
                command: self.command,
                revision: self.revision,
            },
            title: format!("새 종료 조건 · 기준 {} · {}", self.source_name, self.source),
            comparisons,
            focus,
            composing: composing.is_some(),
            applied: false,
        })
    }
}

/// @brief 세 칸을 모두 원래 값으로 돌리면 확인과 초점 이동을 요청하지 않는다.
#[test]
fn restored_termination_has_no_changes()
{
    let values = ["", "20000", "0.0001"];
    let initial = values.map(str::to_owned);
    assert_eq!(compare(&initial, ["", "20000", ""]).1, Some(2));
    assert_eq!(compare(&initial, values), (Vec::new(), None));
}

/// @brief 정수의 선행 영과 비율의 지수 표기 및 이름 공백을 편집 순서대로 유지한다.
#[test]
fn termination_preserves_raw_input_and_order()
{
    let initial = ["", "20000", "0.0001"].map(str::to_owned);
    let (rows, first) = compare(&initial, [" 새 종료 ", "020000", "1e-4"]);
    assert_eq!(first, Some(0));
    assert_eq!(rows, [
        ("새 조건 이름".to_owned(), String::new(), " 새 종료 ".to_owned()),
        ("최대 계산 단계".to_owned(), "20000".to_owned(), "020000".to_owned()),
        ("종료 에너지 비율".to_owned(), "0.0001".to_owned(), "1e-4".to_owned()),
    ]);
}

/// @brief 조합과 오류가 함께 있으면 조합을 지키고 수정 후에는 첫 변경으로 복귀한다.
#[test]
fn termination_returns_to_composition_then_current_error_then_first_change()
{
    let initial = ["", "20000", "0.0001"].map(str::to_owned);
    let (rows, first) = compare(&initial, ["", "24000", "NaN"]);
    let rejected = super::RejectedInput::new(rows.clone(), 2, Some(FIELDS[2].1));
    assert_eq!(input_target(Some(0), rejected.current(&rows), first), Some(0));
    assert_eq!(input_target(None, rejected.current(&rows), first), Some(2));
    let (other, first) = compare(&initial, ["새 조건", "10000", "NaN"]);
    assert_eq!(input_target(None, rejected.current(&other), first), Some(2));
    let (fixed, first) = compare(&initial, ["", "24000", "2.5e-5"]);
    assert_eq!(input_target(None, rejected.current(&fixed), first), Some(1));
    let (restored, first) = compare(&initial, ["", "20000", "0.0001"]);
    assert_eq!(input_target(None, rejected.current(&restored), first), None);
}
