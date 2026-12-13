//! @brief 공기 격자 크기와 성장률을 명시하거나 원문을 미정으로 남긴다.

use super::{Workspace, control, section_title};
use crate::note::Note;
use gpui::{Context, Div, Entity, FocusHandle, Role, div, prelude::*, px, rgb};
use serde_json::Value;
use tracewave_core::{DesktopGradedAir, Error, Result};

const FIELDS: [(&str, &str, &str, &str); 2] = [
    ("solver-air-cell", "공기 셀 폭 (mm)", "air_cell_mm", "settings.mesh_policy.air_cell_mm"),
    ("solver-air-growth", "공기 셀 성장률", "growth_ratio", "settings.mesh_policy.growth_ratio"),
];

pub(super) struct AirDraft
{
    enabled: bool,
    fields: [Entity<Note>; FIELDS.len()],
}

impl AirDraft
{
    pub(super) fn new(policy: &Value, cx: &mut Context<Workspace>) -> Self
    {
        let fields = std::array::from_fn(|index| {
            let (id, name, key, _) = FIELDS[index];
            let stored = &policy[key];
            let value = if stored.is_number() { stored.to_string() } else { String::new() };
            cx.new(|cx| Note::new(id, name, cx).with_tab_index(41 + index as isize).with_value(value))
        });
        Self { enabled: policy["kind"] == "graded_air", fields }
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
        let modes = [
            ("solver-air-unset", "공기 격자 미정", false),
            ("solver-air-graded", "성장 격자 지정", true),
        ];
        div().flex().flex_col().gap_2().child(section_title("공기 격자"))
            .child(div().flex().flex_wrap().gap_2().children(modes.into_iter().enumerate().map(|(index, (id, name, enabled))| {
                let active = self.enabled == enabled;
                control(id, name, 39 + index as isize).role(Role::RadioButton).aria_selected(active)
                    .when(active, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx| view.set_air_mesh_mode(enabled, cx)))
            })))
            .when(self.enabled, |pane| pane.child(div().flex().flex_wrap().gap_2().children(self.fields.iter().map(|input|
                div().flex_1().min_w(px(175.)).child(input.clone())))))
    }
}

impl Workspace
{
    fn set_air_mesh_mode(&mut self, enabled: bool, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if let Some(draft) = view.grid_draft.as_mut().filter(|draft| !draft.composing(cx))
            {
                draft.air.enabled = enabled;
                view.error = None;
                cx.notify();
            }
        }
    }
}
