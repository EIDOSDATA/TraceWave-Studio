//! @brief 방사 기록의 활성 입력과 자동 배치 여부를 비교하고 편집 위치를 보존한다.

use super::{Context, FIELDS, RECORDING, RadiationDraft, Workspace};
use crate::workspace::input_review::{Comparison, DesignDraft, Editor, Owner};

#[cfg(test)]
mod tests;

/// @brief 확인 후 돌아올 수치 입력 또는 기록 여부 선택 단추다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target
{
    Input(usize),
    Recording(usize),
}

/// @brief 표시와 검증에서 같은 순서로 읽는 저장 조건 또는 편집 원문이다.
#[derive(Clone, Copy)]
struct Snapshot<'a>
{
    enabled: bool,
    values: [&'a str; FIELDS.len()],
}

impl Snapshot<'_>
{
    /// @brief 끝에서 생략한 주파수와 중간 누락을 구별하고 자동 거리와 0을 따로 표시한다.
    fn value(&self, index: usize) -> String
    {
        if index == 0
        {
            return self.values[0].to_owned();
        }
        if !self.enabled
        {
            return "해당 없음".to_owned();
        }
        let raw = self.values[index];
        if raw.trim().is_empty()
        {
            let empty = match index
            {
                2 if self.values[3].trim().is_empty() => "미지정",
                3 => "미지정",
                6 => "자동 배치",
                _ => "",
            };
            if raw.is_empty()
            {
                return empty.to_owned();
            }
            let label = if empty.is_empty() { "빈 입력" } else { empty };
            return format!("{label} · 공백 「{raw}」");
        }
        /// @brief 상태 문구를 직접 붙여 넣은 경우도 다른 원문으로 판정한다.
        const LABELS: [&str; 5] = ["자동 배치", "미지정", "빈 입력", "해당 없음", "입력 원문"];
        if LABELS.iter().any(|label| raw.starts_with(*label))
        {
            return format!("입력 원문 「{raw}」");
        }
        raw.to_owned()
    }
}

/// @brief 이름, 기록 여부, 주파수, 각도와 거리 순으로 변경한 행만 추가한다.
fn compare(initial: Snapshot<'_>, current: Snapshot<'_>, rows: &mut Vec<Comparison>) -> Option<Target>
{
    let mut first = None;
    let mut append = |target, title: &str, before: String, after: String|
    {
        if before != after
        {
            first.get_or_insert(target);
            rows.push((title.to_owned(), before, after));
        }
    };
    append(Target::Input(0), FIELDS[0].1, initial.value(0), current.value(0));
    let previous = RECORDING.iter().position(|entry| entry.2 == initial.enabled)?;
    let selected = RECORDING.iter().position(|entry| entry.2 == current.enabled)?;
    append(Target::Recording(selected), "방사 기록", RECORDING[previous].1.to_owned(), RECORDING[selected].1.to_owned());
    for (index, (_, title, _)) in FIELDS.iter().enumerate().skip(1)
    {
        append(Target::Input(index), title, initial.value(index), current.value(index));
    }
    first
}

impl RadiationDraft
{
    /// @brief 조합 중인 입력, 같은 원문의 검증 오류, 첫 변경 순으로 복귀한다.
    pub(in crate::workspace::solver_conditions) fn review_input(&self, cx: &Context<Workspace>) -> Option<DesignDraft>
    {
        let inputs = self.inputs.each_ref().map(|input| input.read(cx));
        let initial = Snapshot
        {
            enabled: self.initial_enabled,
            values: self.initial.each_ref().map(String::as_str),
        };
        let current = Snapshot
        {
            enabled: self.enabled,
            values: inputs.map(|input| input.value()),
        };
        let mut comparisons = Vec::new();
        let first = compare(initial, current, &mut comparisons);
        let composing = inputs.iter().enumerate().find(|(index, input)|
        {
            (*index == 0 || self.enabled) && input.committed_value().is_none()
        });
        if first.is_none() && composing.is_none()
        {
            return None;
        }
        let focus = if let Some((_, input)) = composing
        {
            input.focus.clone()
        }
        else if let Some((rejected, focus)) = &self.rejected && *rejected == comparisons
        {
            focus.clone()
        }
        else
        {
            match first?
            {
                Target::Input(index) => inputs[index].focus.clone(),
                Target::Recording(index) => self.option_focus[index].handle(),
            }
        };
        Some(DesignDraft
        {
            owner: Owner
            {
                editor: Editor::SolverRadiation,
                object: self.source,
                command: self.command,
                revision: self.revision,
            },
            title: format!("새 방사 기록 조건 · 기준 {} · {}", self.source_name, self.source),
            comparisons,
            focus,
            composing: composing.is_some(),
            applied: false,
        })
    }
}
