//! @brief 공기 격자 크기와 성장률을 명시하거나 원문을 미정으로 남긴다.

use super::{Workspace, control, section_title};
use crate::note::Note;
use crate::workspace::FocusTarget;
use crate::workspace::input_review::{Comparison, changed};
use gpui::{Context, Div, Entity, FocusHandle, Role, Window, div, prelude::*, px, rgb};
use serde_json::Value;
use tracewave_core::{DesktopGradedAir, Error, Result};

const FIELDS: [(&str, &str, &str, &str); 2] = [
    ("solver-air-cell", "공기 셀 폭 (mm)", "air_cell_mm", "settings.mesh_policy.air_cell_mm"),
    ("solver-air-growth", "공기 셀 성장률", "growth_ratio", "settings.mesh_policy.growth_ratio"),
];

const MODES: [(&str, &str, bool); 2] = [
    ("solver-air-unset", "공기 격자 미정", false),
    ("solver-air-graded", "성장 격자 지정", true),
];

pub(super) struct AirDraft
{
    initial_enabled: bool,
    initial: [String; FIELDS.len()],
    enabled: bool,
    fields: [Entity<Note>; FIELDS.len()],
    mode_focus: [FocusTarget; MODES.len()],
    input_focus: [FocusTarget; FIELDS.len()],
}

/// @brief 지정 상태를 바꿀 때 숨긴 칸의 임시값 대신 실제 반영할 미정 상태를 표시한다.
fn compare_air(
    initial_enabled: bool, initial: &[String; FIELDS.len()], enabled: bool,
    current: [&str; FIELDS.len()], rows: &mut Vec<Comparison>,
) -> Option<usize>
{
    let before = MODES[usize::from(initial_enabled)].1;
    let after = MODES[usize::from(enabled)].1;
    rows.extend(changed("공기 격자", before, after));
    let mut first = None;
    for (index, (_, title, _, _)) in FIELDS.into_iter().enumerate()
    {
        let before = if initial_enabled
        {
            initial[index].as_str()
        }
        else
        {
            "미정"
        };
        let after = if enabled
        {
            current[index]
        }
        else
        {
            "미정"
        };
        if let Some(row) = changed(title, before, after)
        {
            first.get_or_insert(index);
            rows.push(row);
        }
    }
    first
}

impl AirDraft
{
    /// @brief 편집기로 전달한 원문과 초점을 보관해 이탈 확인에서도 같은 문자열을 사용한다.
    pub(super) fn new(policy: &Value, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let initial = FIELDS.map(|(_, _, key, _)|
        {
            let stored = &policy[key];
            if stored.is_number()
            {
                stored.to_string()
            }
            else
            {
                String::new()
            }
        });
        let fields: [_; FIELDS.len()] = std::array::from_fn(|index|
        {
            let (id, name, _, _) = FIELDS[index];
            cx.new(|cx| Note::new(id, name, cx).with_tab_index(41 + index as isize).with_value(initial[index].clone()))
        });
        let enabled = policy["kind"] == "graded_air";
        let mode_focus = std::array::from_fn(|index| FocusTarget::new(39 + index as isize, window, cx));
        let input_focus = fields.each_ref().map(|input| FocusTarget::for_input(input.read(cx).focus.clone(), window, cx));
        Self { initial_enabled: enabled, initial, enabled, fields, mode_focus, input_focus }
    }

    /// @brief 조합 중인 칸을 우선하고 미정으로 바꾼 경우에는 보이는 단추로 복귀한다.
    pub(super) fn review_changes(&self, rows: &mut Vec<Comparison>, cx: &Context<Workspace>) -> Option<FocusHandle>
    {
        let inputs = self.fields.each_ref().map(|input| input.read(cx));
        let current = inputs.map(|input| input.value());
        let first = compare_air(self.initial_enabled, &self.initial, self.enabled, current, rows);
        if self.enabled
        {
            let composing = inputs.iter().position(|input| input.committed_value().is_none());
            if let Some(index) = composing.or(first)
            {
                return Some(self.input_focus[index].handle());
            }
        }
        (self.initial_enabled != self.enabled).then(|| self.mode_focus[usize::from(self.enabled)].handle())
    }

    pub(super) fn composing(&self, cx: &Context<Workspace>) -> bool
    {
        self.enabled && self.fields.iter().any(|input| input.read(cx).committed_value().is_none())
    }

    pub(super) fn error_focus(&self, path: &str, cx: &Context<Workspace>) -> Option<FocusHandle>
    {
        let index = FIELDS.iter().position(|(_, _, _, field)| field == &path)?;
        Some(self.fields[index].read(cx).focus.clone())
    }

    pub(super) fn value(&self, cx: &Context<Workspace>) -> Result<Option<DesktopGradedAir>>
    {
        if !self.enabled
        {
            return Ok(None);
        }
        let number = |index: usize| {
            let path = FIELDS[index].3;
            self.fields[index].read(cx).committed_value().and_then(|raw| raw.trim().parse::<f64>().ok())
                .filter(|value| value.is_finite()).ok_or_else(|| Error::FieldContext {
                    cause: Box::new(Error::Unit("공기 격자의 유한한 숫자를 입력하십시오.")), path,
                })
        };
        Ok(Some(DesktopGradedAir { air_cell_mm: number(0)?, growth_ratio: number(1)? }))
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        div().flex().flex_col().gap_2().child(section_title("공기 격자"))
            .child(div().flex().flex_wrap().gap_2().children(MODES.into_iter().enumerate().map(|(index, (id, name, enabled))|
            {
                let active = self.enabled == enabled;
                self.mode_focus[index].track(control(id, name, 39 + index as isize).role(Role::RadioButton).aria_selected(active)
                    .when(active, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx| view.set_air_mesh_mode(enabled, cx))))
            })))
            .when(self.enabled, |pane| pane.child(div().flex().flex_wrap().gap_2()
                .children(self.fields.iter().zip(&self.input_focus).map(|(input, focus)|
                {
                    focus.track_input(input.clone()).flex_1().min_w(px(175.))
                }))))
    }
}

#[cfg(test)]
mod tests;

impl Workspace
{
    fn set_air_mesh_mode(&mut self, enabled: bool, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if let Some(draft) = view.grid_draft.as_mut().filter(|draft| !draft.composing(cx))
            {
                draft.air.enabled = enabled;
                super::RejectedInput::clear_group(&mut view.error, &mut draft.rejected);
                cx.notify();
            }
        }
    }
}
