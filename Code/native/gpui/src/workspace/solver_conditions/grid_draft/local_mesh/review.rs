//! @brief 검증 전의 국부 격자 입력을 비교한다. 저장할 수 없는 값도 원문 그대로 보여 준다.

#[cfg(test)]
mod tests;

use super::{AXES, Context, Entity, FocusHandle, Note, RuleDraft, RuleTarget, Value, Workspace, initial_number};
use crate::workspace::input_review::{Comparison, changed};

/// @brief 대상 선택과 수량 입력 모두에서 원문과 초점을 함께 보관한다.
struct Field<F>
{
    title: String,
    initial: String,
    current: String,
    composing: bool,
    focus: F,
}

impl Field<FocusHandle>
{
    /// @brief 숫자 변환이나 공백 제거에 앞서 현재 입력기에서 값을 읽는다.
    fn read(title: String, initial: String, input: &Entity<Note>, cx: &Context<Workspace>) -> Self
    {
        let note = input.read(cx);
        Self
        {
            title,
            initial,
            current: note.value().to_owned(),
            composing: note.committed_value().is_none(),
            focus: note.focus.clone(),
        }
    }
}

/// @brief 규칙 번호와 대상을 한 번만 표시한다. 폭만 고친 경우에도 대상의 식별자를 남긴다.
fn compare<F>(
    index: usize, adding: bool, target: Field<F>, values: Vec<Field<F>>, rows: &mut Vec<Comparison>,
) -> Option<F>
{
    let mut first = None;
    let mut composing = None;
    let mut changes = Vec::new();
    let target_changed = target.initial != target.current;
    if target.composing
    {
        composing = Some(target.focus);
    }
    else if target_changed
    {
        first = Some(target.focus);
    }
    for field in values
    {
        let row = changed(&field.title, &field.initial, &field.current);
        if field.composing
        {
            composing.get_or_insert(field.focus);
        }
        else if row.is_some()
        {
            first.get_or_insert(field.focus);
        }
        if let Some(row) = row
        {
            changes.push(row);
        }
    }
    if target_changed || !changes.is_empty()
    {
        let action = if adding
        {
            "추가"
        }
        else
        {
            "수정"
        };
        let before = if adding
        {
            "규칙 없음".to_owned()
        }
        else
        {
            target.initial
        };
        rows.push((format!("국부 격자 {}번 {action} · {}", index + 1, target.title), before, target.current));
        rows.extend(changes);
    }
    composing.or(first)
}

impl RuleDraft
{
    /// @brief 원본 객체 또는 명시 간극의 선택, 경계, 축별 목표 폭과 우선순위를 편집 순서로 대조한다.
    pub(super) fn review(
        &self, previous: Option<&Value>, rows: &mut Vec<Comparison>, cx: &Context<Workspace>,
    ) -> Option<FocusHandle>
    {
        let stored = previous.unwrap_or(&Value::Null);
        let mut values = Vec::new();
        let target = match &self.target
        {
            RuleTarget::Object(object) =>
            {
                let (title, initial, current) = object.review_target(stored);
                Field
                {
                    title: title.to_owned(),
                    initial,
                    current,
                    composing: false,
                    focus: object.choice_focus().unwrap_or_else(|| self.widths[0].read(cx).focus.clone()),
                }
            }
            RuleTarget::Gap(gap) =>
            {
                let (name, coordinates) = gap.review_inputs();
                for (index, input) in coordinates.iter().enumerate()
                {
                    let old = &stored["bounds_mm"][index / 2][index % 2];
                    values.push(Field::read(super::gap::coordinate_title(index), initial_number(old), input, cx));
                }
                let initial = stored["name"].as_str().unwrap_or_default().to_owned();
                Field::read("간극 이름".to_owned(), initial, name, cx)
            }
        };
        for ((axis, title), input) in AXES.into_iter().zip(&self.widths)
        {
            let initial = initial_number(&stored["max_cell_mm"][axis]);
            values.push(Field::read(format!("{title} 목표 폭 (mm)"), initial, input, cx));
        }
        let priority = stored["priority"].as_u64().unwrap_or_default().to_string();
        values.push(Field::read("우선순위".to_owned(), priority, &self.priority, cx));
        compare(self.index, previous.is_none(), target, values, rows)
    }
}
