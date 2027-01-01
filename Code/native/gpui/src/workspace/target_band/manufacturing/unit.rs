//! @brief 제조 한계에서 물리 수량과 원래 출처를 유지하며 표시 단위만 바꾼다.

use super::{Limit, editor::Edit};
use super::super::{Workspace, control, field, label, project_choices, project_field, rows, section_title, uuid};
use crate::{note::Note, workspace::{FocusTarget, named_control}};
use gpui::{App, Context, Div, Entity, Role, Subscription, Window, div, prelude::*, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

pub(super) struct UnitDraft
{
    pub(super) record: Uuid,
    pub(super) key: String,
    pub(super) command: Uuid,
    title: String,
    stored: String,
    original: String,
    selected: String,
    units: Vec<(String, FocusTarget)>,
    reason: Entity<Note>,
    reason_focus: FocusTarget,
    apply_focus: FocusTarget,
    cancel_focus: FocusTarget,
    checked: bool,
    _changes: Subscription,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Issue
{
    Unit,
    Reason,
}

/// @brief 단위가 그대로면 선택으로 돌아가고, 확정된 사유는 저장 명령과 같은 조건으로 검사한다.
fn issue(original: &str, selected: &str, reason: Option<&str>) -> Option<Issue>
{
    if original == selected
    {
        return Some(Issue::Unit);
    }
    Project::check_desktop_rule_reason(reason?).err().map(|_| Issue::Reason)
}

impl UnitDraft
{
    fn new(record: Uuid, key: &str, fields: &Value, window: &mut Window, cx: &mut Context<Workspace>) -> Option<Self>
    {
        let unit_key = format!("{key}.unit");
        let units = project_choices(fields, &unit_key).enumerate().map(|(index, (unit, _))| {
            (unit.to_owned(), FocusTarget::new(74 + index as isize, window, cx))
        }).collect::<Vec<_>>();
        if units.len() < 2
        {
            return None;
        }
        let original = field(fields, &unit_key).as_str()?.to_owned();
        let limit = Limit::read(fields, project_field(fields, &format!("{key}.value")), key);
        let title = limit.title.to_owned();
        let stored = format!("저장 표시 단위 · {original} · 저장 한계 {} {}", limit.value, limit.unit);
        let reason = cx.new(|cx| Note::new("manufacturing-unit-reason", "변경 사유", cx).with_tab_index(90));
        let reason_focus = FocusTarget::for_input(reason.read(cx).focus.clone(), window, cx);
        let changes = cx.observe(&reason, |_, _, cx| cx.notify());
        if let Some((_, handle)) = units.iter().find(|(unit, _)| *unit == original)
        {
            handle.focus(window, cx);
        }

        Some(Self
        {
            record, key: key.to_owned(), command: Uuid::new_v4(), title, stored, selected: original.clone(),
            original, units, reason, reason_focus, apply_focus: FocusTarget::new(91, window, cx),
            cancel_focus: FocusTarget::new(92, window, cx), checked: false, _changes: changes,
        })
    }

    fn problem(&self, cx: &App) -> Option<Issue>
    {
        issue(&self.original, &self.selected, self.reason.read(cx).committed_value())
    }

    /// @brief 잘못된 입력을 그대로 두고 해당 위치의 안내만 보여 준다.
    pub(super) fn check_inputs(&mut self, window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        self.checked = true;
        match self.problem(cx)
        {
            Some(Issue::Unit) =>
            {
                if let Some((_, unit)) = self.units.iter().find(|(name, _)| *name == self.original)
                {
                    unit.focus(window, cx);
                }
                false
            }
            Some(Issue::Reason) =>
            {
                self.reason_focus.focus(window, cx);
                false
            }
            None => true,
        }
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
        let problem = if self.checked { self.problem(cx) } else { None };
        let units = self.units.iter().enumerate().map(|(index, (unit, handle))| {
            let selected = *unit == self.selected;
            let unit = unit.clone();
            let caption = if selected { format!("{unit} · 선택됨") } else { unit.clone() };
            handle.track(named_control(format!("manufacturing-unit-option-{unit}"), caption, 74 + index as isize)
                .role(Role::RadioButton).aria_selected(selected)
                .aria_toggled(if selected { gpui::accesskit::Toggled::True } else { gpui::accesskit::Toggled::False })
                .when(selected, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |view, _, _, cx| view.select_manufacturing_unit(command, &unit, cx))))
        });
        let alert = |message: &str| div().id("manufacturing-unit-error").accessibility_id("manufacturing-unit-error")
            .role(Role::Alert).aria_label(message.to_owned()).text_color(rgb(0x942b1b)).child(message.to_owned());
        let reason = div().flex().flex_col().gap_1().child(self.reason.clone())
            .when(problem == Some(Issue::Reason), |panel| panel.child(alert("변경 사유를 1자 이상 512자 이내로 입력하십시오.")));
        let form = div().id(format!("manufacturing-unit-{command}")).w_full().flex().flex_col().gap_2()
            .child(section_title("제조 한계 표시 단위 변경"))
            .child(label("manufacturing-unit-limit", self.title.clone()))
            .child(label("manufacturing-unit-current", self.stored.clone()))
            .child(label("manufacturing-unit-help", "표시 단위만 바꾸며 한계의 물리량과 원래 출처를 유지합니다.".to_owned()))
            .child(div().id("manufacturing-unit-options").accessibility_id("manufacturing-unit-options")
                .role(Role::Group).aria_label("표시 단위").flex().flex_wrap().gap_2().children(units))
            .when(problem == Some(Issue::Unit), |panel| panel.child(alert("다른 표시 단위를 선택하십시오.")))
            .child(self.reason_focus.track_group(reason, |parts| parts.first()))
            .when_some(error.filter(|_| problem.is_none()), |panel, error| panel.child(alert(error)))
            .child(div().flex().gap_2()
                .child(self.apply_focus.track(control("manufacturing-unit-apply", "표시 단위 적용", 91)
                    .on_click(cx.listener(move |view, _, window, cx| view.apply_manufacturing_draft(Edit::Unit(command), window, cx)))))
                .child(self.cancel_focus.track(control("manufacturing-unit-cancel", "취소", 92)
                    .on_click(cx.listener(move |view, _, window, cx| view.cancel_manufacturing_unit(command, window, cx))))));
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
                if draft.selected == draft.original && draft.selected != unit
                {
                    draft.checked = false;
                }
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
            view.unit_focus.focus_after_layout(&self.scroll, window, cx);
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests
{
    use super::{Issue, issue};

    /// @brief 현재 단위를 다시 선택했으면 사유보다 먼저 단위를 묻는다.
    #[test]
    fn unit_change_starts_with_a_different_unit()
    {
        assert_eq!(issue("mm", "mm", Some("")), Some(Issue::Unit));
        assert_eq!(issue("um", "um", Some("제조사 표기")), Some(Issue::Unit));
        assert_eq!(issue("mm", "um", Some("제조사 표기")), None);
    }

    /// @brief 조합 중인 사유에는 오류를 표시하지 않고 확정된 내용은 원문 그대로 검사한다.
    #[test]
    fn unit_reason_uses_the_rule_editor_character_limit()
    {
        assert_eq!(issue("mm", "um", None), None);
        assert_eq!(issue("mm", "um", Some("  ")), Some(Issue::Reason));
        let value = "폭".repeat(512);
        assert_eq!(issue("mm", "um", Some(&value)), None);
        assert_eq!(issue("mm", "um", Some(&format!("{value} "))), Some(Issue::Reason));
    }
}
