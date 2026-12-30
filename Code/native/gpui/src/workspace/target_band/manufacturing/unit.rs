//! @brief 제조 한계에서 물리 수량과 원래 출처를 유지하며 표시 단위만 바꾼다.

use super::editor::Edit;
use super::super::{Workspace, control, field, label, project_choices, project_field, rows, section_title, text, uuid};
use crate::{note::Note, workspace::named_control};
use gpui::{Context, Div, Entity, FocusHandle, Role, Window, div, prelude::*, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

pub(super) struct UnitDraft
{
    pub(super) record: Uuid,
    pub(super) key: String,
    pub(super) command: Uuid,
    title: String,
    original: String,
    selected: String,
    units: Vec<(String, FocusHandle)>,
    reason: Entity<Note>,
}

impl UnitDraft
{
    fn new(record: Uuid, key: &str, fields: &Value, window: &mut Window, cx: &mut Context<Workspace>) -> Option<Self>
    {
        let unit_key = format!("{key}.unit");
        let units = project_choices(fields, &unit_key).enumerate().map(|(index, (unit, _))| {
            (unit.to_owned(), cx.focus_handle().tab_index(74 + index as isize).tab_stop(true))
        }).collect::<Vec<_>>();
        if units.len() < 2
        {
            return None;
        }
        let original = field(fields, &unit_key).as_str()?.to_owned();
        let title = text(&project_field(fields, &format!("{key}.value"))["label"]).to_owned();
        let reason = cx.new(|cx| Note::new("manufacturing-unit-reason", "변경 사유", cx).with_tab_index(90));
        if let Some((_, handle)) = units.iter().find(|(unit, _)| *unit == original)
        {
            handle.focus(window, cx);
        }

        Some(Self { record, key: key.to_owned(), command: Uuid::new_v4(), title, selected: original.clone(), original, units, reason })
    }

    pub(super) fn changes(&self, cx: &Context<Workspace>) -> Result<(Value, String)>
    {
        if self.selected == self.original
        {
            return Err(Error::Conflict("다른 표시 단위를 선택하십시오."));
        }
        let reason = self.reason.read(cx).committed_value().ok_or(Error::Conflict("변경 사유의 문자 조합을 완료하십시오."))?;
        Ok((json!({format!("{}.unit", self.key): self.selected}), reason.to_owned()))
    }

    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        let command = self.command;
        let units = self.units.iter().enumerate().map(|(index, (unit, handle))| {
            let selected = *unit == self.selected;
            let unit = unit.clone();
            named_control(format!("manufacturing-unit-option-{unit}"), unit.clone(), 74 + index as isize)
                .role(Role::RadioButton).track_focus(handle).aria_selected(selected)
                .aria_toggled(if selected { gpui::accesskit::Toggled::True } else { gpui::accesskit::Toggled::False })
                .when(selected, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |view, _, _, cx| view.select_manufacturing_unit(command, &unit, cx)))
        });
        let form = div().id(format!("manufacturing-unit-{command}")).w_full().flex().flex_col().gap_2()
            .child(section_title("제조 한계 표시 단위 변경"))
            .child(label("manufacturing-unit-limit", self.title.clone()))
            .child(label("manufacturing-unit-current", format!("저장 표시 단위 · {}", self.original)))
            .child(div().id("manufacturing-unit-options").accessibility_id("manufacturing-unit-options")
                .role(Role::Group).aria_label("표시 단위").flex().flex_wrap().gap_2().children(units))
            .child(self.reason.clone())
            .when_some(error, |panel, error| panel.child(div().id("manufacturing-unit-error").accessibility_id("manufacturing-unit-error")
                .role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())))
            .child(div().flex().gap_2()
                .child(control("manufacturing-unit-apply", "표시 단위 적용", 91)
                    .on_click(cx.listener(move |view, _, window, cx| view.apply_manufacturing_draft(Edit::Unit(command), window, cx))))
                .child(control("manufacturing-unit-cancel", "취소", 92)
                    .on_click(cx.listener(move |view, _, window, cx| view.cancel_manufacturing_unit(command, window, cx)))));
        div().w_full().child(form)
    }
}

impl Workspace
{
    pub(super) fn begin_manufacturing_unit(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
            && !view.editing() && self.project.head() == self.project.saved_revision()
            && view.selected_key() == Some(key)
        {
            let record = view.selected.and_then(|id| rows(&view.report["records"]).iter().find(|row| uuid(&row["id"]) == Some(id))
                .map(|row| (id, row)));
            if let Some((id, row)) = record
            {
                view.unit = UnitDraft::new(id, key, &row["fields"], window, cx);
                view.error = None;
                self.scroll.set_offset(Default::default());
                cx.notify();
            }
        }
    }

    fn select_manufacturing_unit(&mut self, command: Uuid, unit: &str, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
            && view.accepts_edit(Edit::Unit(command))
        {
            if let Some(draft) = &mut view.unit
            {
                draft.selected = unit.to_owned();
                view.error = None;
                cx.notify();
            }
        }
    }

    fn cancel_manufacturing_unit(&mut self, command: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
            && view.accepts_edit(Edit::Unit(command))
        {
            view.unit = None;
            view.error = None;
            view.unit_focus.focus(window, cx);
            self.scroll.set_offset(Default::default());
            cx.notify();
        }
    }
}
