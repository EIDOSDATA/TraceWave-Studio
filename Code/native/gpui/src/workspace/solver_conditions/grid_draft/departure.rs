//! @brief 새 격자 조건의 수량과 세부 설정을 같은 기준 조건에서 비교한다.

use super::{Comparison, Context, FIELDS, GridDraft, Workspace};
use crate::workspace::input_review::{DesignDraft, Editor, Owner, changed};

/// @brief 숫자로 변환하기 전의 값과 단위를 비교하고 첫 번째 변경 위치를 기록한다.
fn compare_fields(
    initial: &[String; FIELDS.len()], current: [&str; FIELDS.len()], rows: &mut Vec<Comparison>,
) -> Option<usize>
{
    let mut first = None;
    for (index, (_, title, _, _)) in FIELDS.into_iter().enumerate()
    {
        if let Some(row) = changed(title, &initial[index], current[index])
        {
            first.get_or_insert(index);
            rows.push(row);
        }
    }
    first
}

impl GridDraft
{
    /// @brief 조합 중인 입력, 현재 값에 대한 오류, 첫 변경 순서로 복귀한다.
    pub(in crate::workspace::solver_conditions) fn review_input(&self, cx: &Context<Workspace>) -> Option<DesignDraft>
    {
        let mut comparisons = Vec::new();
        let inputs = self.inputs.each_ref().map(|input| input.read(cx));
        let current = inputs.map(|input| input.value());
        let first = compare_fields(&self.initial, current, &mut comparisons);
        let air = self.air.review_changes(&mut comparisons, cx);
        let symmetry = self.symmetry.review_changes(&mut comparisons, cx);
        let boundary = self.boundary.review_changes(&mut comparisons, cx);
        let local = self.local.review_changes(&mut comparisons, cx);
        let composing = self.composing(cx);
        if comparisons.is_empty() && !composing
        {
            return None;
        }
        let focus = if let Some(input) = inputs.iter().find(|input| input.committed_value().is_none())
        {
            input.focus.clone()
        }
        else if self.air.composing(cx)
        {
            air?
        }
        else if self.symmetry.composing(cx)
        {
            symmetry?
        }
        else if self.local.composing(cx)
        {
            local?
        }
        else if let Some(focus) = self.rejected.as_ref().and_then(|issue| issue.current(&comparisons))
        {
            focus.clone()
        }
        else
        {
            first.map(|index| self.input_focus[index].handle()).or(air).or(symmetry).or(boundary).or(local)?
        };
        Some(DesignDraft
        {
            owner: Owner
            {
                editor: Editor::SolverGrid,
                object: self.source,
                command: self.command,
                revision: self.revision,
            },
            title: format!("새 격자 조건 · 기준 {} · {}", self.source_name, self.source),
            comparisons,
            focus,
            composing,
            applied: false,
        })
    }
}

/// @brief 공기 여유가 그대로라면 이름과 경계 변경 뒤에도 오류가 남고 수치 정정 후 사라진다.
#[test]
fn padding_rejection_tracks_only_the_entered_quantity()
{
    use super::RejectedInput;
    let initial = ["", "1", "18", "0.025", "2"].map(str::to_owned);
    let mut before = Vec::new();
    compare_fields(&initial, ["이전", "1", "18x", "0.025", "2"], &mut before);
    let mut issue = Some(RejectedInput::new(before.clone(), 2, Some(FIELDS[2].1)));
    let mut error = Some("settings.air_padding_mm".to_owned());
    RejectedInput::clear_group(&mut error, &mut issue);
    assert!(error.is_some());
    let mut rows = Vec::new();
    compare_fields(&initial, ["새 이름", "1", "18x", "0.025", "2"], &mut rows);
    assert_eq!(issue.as_ref().unwrap().current(&rows), Some(&2));
    rows[1].2 = "24".to_owned();
    assert_eq!(issue.as_ref().unwrap().current(&rows), None);
    rows.pop();
    assert_eq!(issue.as_ref().unwrap().current(&rows), None);
    let mut group = Some(RejectedInput::new(before, 3, None));
    RejectedInput::clear_group(&mut error, &mut group);
    assert!(error.is_none() && group.is_none());
}

/// @brief 기준값을 그대로 두면 이동을 막지 않고, 수치의 표기 변경과 미정·오류를 구분한다.
#[test]
fn grid_compares_only_changed_raw_text_with_units()
{
    let values = ["", "1", "18", "0.025", "3"];
    let initial = values.map(str::to_owned);
    let mut rows = Vec::new();
    assert_eq!(compare_fields(&initial, values, &mut rows), None);
    assert!(rows.is_empty());
    let edited = ["", "1.00", " 틀림 ", "0.025", ""];
    assert_eq!(compare_fields(&initial, edited, &mut rows), Some(1));
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0], ("최대 셀 크기 (mm)".to_owned(), "1".to_owned(), "1.00".to_owned()));
    assert_eq!(rows[1].2, " 틀림 ");
    assert_eq!(rows[2].1, "3");
    assert!(rows[2].2.is_empty());
}
