//! @brief 필드 기록 영역에 따라 실제로 적용될 항목만 이탈 전에 비교한다.

use super::{Context, FIELDS, FieldDraft, MAGNETIC, REGIONS, Region, Workspace};
use crate::workspace::input_review::{Comparison, DesignDraft, Editor, Owner};

#[cfg(test)]
mod tests;

/// @brief 화면에 표시된 입력 순서대로 첫 변경의 복귀 대상을 구분한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target
{
    Input(usize),
    Area(usize),
    Magnetic(usize),
}

/// @brief 기록 여부와 단면 방향을 각 시점의 입력 원문과 함께 유지한다.
#[derive(Clone, Copy)]
struct Snapshot<'a>
{
    region: Region,
    magnetic: Option<bool>,
    values: [&'a str; FIELDS.len()],
}

impl<'a> Snapshot<'a>
{
    /// @brief 기록하지 않으면 이름만 쓰고 단면의 법선축은 끝 좌표를 쓰지 않는다.
    fn value(&self, index: usize) -> Option<&'a str>
    {
        let active = match self.region
        {
            Region::Unset => index == 0,
            Region::Plane(axis) => index != 3 + 2 * axis,
            Region::Volume => true,
        };
        active.then_some(self.values[index])
    }
}

/// @brief 미사용 여부부터 비교하여 빈 입력과 숫자 원문을 그대로 보존한다.
fn compare_fields(initial: Snapshot<'_>, current: Snapshot<'_>, rows: &mut Vec<Comparison>) -> Option<Target>
{
    let previous_area = REGIONS.iter().position(|entry| entry.0 == initial.region)?;
    let area = REGIONS.iter().position(|entry| entry.0 == current.region)?;
    let previous_h = MAGNETIC.iter().position(|entry| entry.0 == initial.magnetic)?;
    let magnetic = MAGNETIC.iter().position(|entry| entry.0 == current.magnetic)?;
    let mut first = None;
    let mut compare = |target, title: &str, before: Option<&str>, after: Option<&str>|
    {
        if before != after
        {
            first.get_or_insert(target);
            rows.push((
                title.to_owned(),
                before.unwrap_or("해당 없음").to_owned(),
                after.unwrap_or("해당 없음").to_owned(),
            ));
        }
    };
    compare(Target::Input(0), FIELDS[0].1, initial.value(0), current.value(0));
    compare(Target::Area(area), "기록 영역", Some(REGIONS[previous_area].2), Some(REGIONS[area].2));
    let labels = if current.region == Region::Unset { initial.region } else { current.region };
    for index in 1..FIELDS.len()
    {
        compare(Target::Input(index), labels.title(index), initial.value(index), current.value(index));
    }
    compare(
        Target::Magnetic(magnetic), "자기장 H",
        (initial.region != Region::Unset).then_some(MAGNETIC[previous_h].2),
        (current.region != Region::Unset).then_some(MAGNETIC[magnetic].2),
    );
    first
}

impl FieldDraft
{
    /// @brief 활성 입력의 조합, 같은 원문에서 난 오류, 첫 변경 순으로 초점을 돌린다.
    pub(in crate::workspace::solver_conditions) fn review_input(&self, cx: &Context<Workspace>) -> Option<DesignDraft>
    {
        let inputs = self.inputs.each_ref().map(|input| input.read(cx));
        let initial = Snapshot
        {
            region: self.initial_region,
            magnetic: self.initial_magnetic,
            values: self.initial.each_ref().map(String::as_str),
        };
        let current = Snapshot
        {
            region: self.region,
            magnetic: self.magnetic,
            values: inputs.map(|input| input.value()),
        };
        let mut comparisons = Vec::new();
        let first = compare_fields(initial, current, &mut comparisons);
        let composing = inputs.iter().enumerate().find(|(index, input)|
        {
            current.value(*index).is_some() && input.committed_value().is_none()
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
                Target::Area(index) => self.area_focus[index].handle(),
                Target::Magnetic(index) => self.magnetic_focus[index].handle(),
            }
        };
        Some(DesignDraft
        {
            owner: Owner
            {
                editor: Editor::SolverField,
                object: self.source,
                command: self.command,
                revision: self.revision,
            },
            title: format!("새 필드 기록 조건 · 기준 {} · {}", self.source_name, self.source),
            comparisons,
            focus,
            composing: composing.is_some(),
            applied: false,
        })
    }
}
