//! @brief 제조 규칙 초안의 변경값을 공용 규칙 검증과 저장 개정에 연결한다.

use super::{Applied, Manufacturing, Workspace, control, field, rows, section_title, uuid};
use super::super::target_constraints::{LimitDraft, LimitMode};
use crate::{note::Note, workspace::scroll_focus};
use gpui::{Context, Div, Entity, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

mod feedback;
#[cfg(test)]
mod tests;

pub(super) struct Draft
{
    record: Option<Uuid>,
    command: Uuid,
    name: Entity<Note>,
    version: Entity<Note>,
    limits: Vec<(String, LimitDraft)>,
    reason: Entity<Note>,
    heading: ScrollAnchor,
    actions: ScrollAnchor,
    _scroll_reason: Subscription,
    checked: bool,
    _watches: Vec<Subscription>,
}

impl Draft
{
    fn new(record: Option<Uuid>, fields: &Value, scroll: ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let name = cx.new(|cx| Note::new("manufacturing-draft-name", "규칙 묶음 이름", cx).with_tab_index(72)
            .with_value(field(fields, "name").as_str().unwrap_or_default().to_owned()));
        let version = cx.new(|cx| Note::new("manufacturing-draft-version", "자료 개정", cx).with_tab_index(73)
            .with_value(field(fields, "version").as_str().unwrap_or_default().to_owned()));
        let limits: Vec<_> = rows(fields).iter().filter_map(|descriptor| descriptor["key"].as_str()?.strip_suffix(".value"))
            .enumerate().map(|(index, key)| (key.to_owned(), LimitDraft::new(fields, key, tab(index), &scroll, window, cx))).collect();
        let reason = cx.new(|cx| Note::new("manufacturing-draft-reason", "변경 사유", cx).with_tab_index(120));
        let heading = ScrollAnchor::for_handle(scroll.clone());
        let actions = ScrollAnchor::for_handle(scroll);
        let scroll_reason = scroll_focus(&reason.read(cx).focus.clone(), &actions, window, cx);
        name.read(cx).focus.clone().focus(window, cx);

        let mut watches = Self::observe_inputs(&limits, [&name, &version, &reason], cx);
        for input in [&name, &version]
        {
            watches.push(scroll_focus(&input.read(cx).focus.clone(), &heading, window, cx));
        }
        Self
        {
            record, command: Uuid::new_v4(), name, version, limits, reason, heading, actions,
            _scroll_reason: scroll_reason, checked: false, _watches: watches,
        }
    }

    fn changes(&self, cx: &Context<Workspace>) -> Result<(Value, String)>
    {
        let name = self.name.read(cx).committed_value().ok_or(Error::Conflict("규칙 이름의 문자 조합을 완료하십시오."))?;
        let version = self.version.read(cx).committed_value().ok_or(Error::Conflict("자료 개정의 문자 조합을 완료하십시오."))?;
        let reason = self.reason.read(cx).committed_value().ok_or(Error::Conflict("변경 사유의 문자 조합을 완료하십시오."))?;
        let mut values = Map::from_iter([("name".to_owned(), json!(name)), ("version".to_owned(), json!(version))]);
        for (key, limit) in &self.limits
        {
            limit.write_changes(key, &mut values, cx)?;
        }
        Ok((Value::Object(values), reason.to_owned()))
    }

    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        let title = if self.record.is_some() { "제조 규칙 편집" } else { "새 제조 규칙" };
        let limits = self.limits.iter().enumerate().map(|(index, (key, limit))|
        {
            limit.render(key, tab(index), move |view, mode, window, cx| view.set_manufacturing_limit_mode(index, mode, window, cx), cx)
                .when_some(self.limit_alert(key, limit, cx), |card, alert| card.border_color(rgb(0x942b1b)).child(alert))
        });
        let cards = div().flex().flex_wrap().gap_2().children(limits);
        div().w_full().flex().flex_col().gap_2()
            .child(section_title(title).anchor_scroll(Some(self.heading.clone()))).child(self.name.clone())
            .when_some(self.text_alert("name", &self.name, cx), |panel, alert| panel.child(alert))
            .child(self.version.clone())
            .when_some(self.text_alert("version", &self.version, cx), |panel, alert| panel.child(alert))
            .child(cards)
            .child(div().id("manufacturing-draft-actions").anchor_scroll(Some(self.actions.clone())).flex().flex_col().gap_2()
                .child(self.reason.clone())
                .when_some(self.text_alert("reason", &self.reason, cx), |panel, alert| panel.child(alert))
                .when_some(error, |panel, error| panel.child(div().id("manufacturing-draft-error")
                    .accessibility_id("manufacturing-draft-error").role(Role::Alert).aria_label(error.to_owned())
                    .child(crate::workspace::input_review::input_detail(error).to_owned())))
                .child(div().flex().gap_2()
                    .child(control("manufacturing-draft-apply", "제조 규칙 적용", 121)
                        .on_click(cx.listener(|view, _, window, cx| view.apply_manufacturing_draft(window, cx))))
                    .child(control("manufacturing-draft-cancel", "취소", 122)
                        .on_click(cx.listener(|view, _, window, cx| view.cancel_manufacturing_draft(window, cx))))))
    }
}

fn tab(index: usize) -> isize
{
    80 + 5 * index as isize
}

impl Manufacturing
{
    pub(in crate::workspace::target_band) fn editing(&self) -> bool
    {
        self.draft.is_some() || self.unit.is_some() || self.pending.is_some()
    }

    pub(in crate::workspace::target_band) fn applied(&self) -> Option<Uuid>
    {
        self.pending.as_ref().map(|pending| pending.revision)
    }

    pub(in crate::workspace::target_band) fn save_focus(&self) -> FocusHandle
    {
        if self.pending.as_ref().is_some_and(|pending| pending.limit.is_some())
        {
            self.unit_focus.clone()
        }
        else
        {
            self.edit_focus.clone()
        }
    }

    pub(in crate::workspace::target_band) fn refresh_saved(&mut self, project: &Project, saved: Uuid) -> Result<()>
    {
        self.report = project.desktop_saved_manufacturing(saved)?;
        if let Some(pending) = self.pending.take()
        {
            self.selected = Some(pending.record);
            self.limit = pending.limit;
        }
        self.verification.refresh(project, self.selected);
        self.issues.reset();
        self.error = None;
        Ok(())
    }
}

impl Workspace
{
    pub(super) fn begin_manufacturing_draft(&mut self, create: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
        {
            let result = (|| {
                let saved = uuid(&view.report["revision_id"]).ok_or(Error::Integrity("제조 규칙의 저장 개정이 없습니다."))?;
                let record = if create
                {
                    None
                }
                else
                {
                    Some(view.selected.ok_or(Error::Conflict("편집할 제조 규칙을 선택하십시오."))?)
                };
                let fields = Value::Array(self.project.desktop_manufacturing_edit_fields(saved, record)?);
                Ok::<_, Error>(Draft::new(record, &fields, self.scroll.clone(), window, cx))
            })();
            match result
            {
                Ok(draft) =>
                {
                    view.draft = Some(draft);
                    view.error = None;
                    self.scroll.set_offset(Default::default());
                }
                Err(error) => view.error = Some(error.to_string()),
            }
            cx.notify();
        }
    }

    pub(super) fn apply_manufacturing_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
        {
            let result = (|| {
                let saved = uuid(&view.report["revision_id"]).ok_or(Error::Integrity("제조 규칙의 저장 개정이 없습니다."))?;
                let (record, command, limit, (values, reason)) = if let Some(unit) = &view.unit
                {
                    (Some(unit.record), unit.command, Some(unit.key.clone()), unit.changes(cx)?)
                }
                else
                {
                    let draft = view.draft.as_mut().ok_or(Error::Conflict("열린 제조 규칙 초안이 없습니다."))?;
                    let changes = draft.changes(cx)?;
                    if !draft.check_inputs(window, cx)
                    {
                        return Ok(None);
                    }
                    (draft.record, draft.command, None, changes)
                };
                let receipt = self.project.apply_desktop_manufacturing(saved, record, command, &values, &reason)?;
                let record = record.or_else(|| receipt.changed_ids.first().copied())
                    .ok_or(Error::Integrity("적용한 제조 규칙의 ID가 없습니다."))?;
                Ok::<_, Error>(Some(Applied { revision: receipt.new_revision, record, limit }))
            })();
            match result
            {
                Ok(None) => view.error = None,
                Ok(Some(pending)) =>
                {
                    view.draft = None;
                    view.unit = None;
                    view.pending = Some(pending);
                    view.error = None;
                    self.scroll.set_offset(Default::default());
                    if let Some(focus) = &self.save_revision_focus
                    {
                        focus.focus(window, cx);
                    }
                }
                Err(error) => view.error = Some(error.to_string()),
            }
            cx.notify();
        }
    }

    pub(super) fn cancel_manufacturing_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
        {
            if let Some(draft) = view.draft.take()
            {
                let focus = if draft.record.is_some() { &view.edit_focus } else { &view.new_focus };
                focus.focus(window, cx);
                self.scroll.set_offset(Default::default());
                view.error = None;
                cx.notify();
            }
        }
    }

    fn set_manufacturing_limit_mode(&mut self, index: usize, mode: LimitMode, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut()).and_then(|view| view.draft.as_mut())
        {
            if let Some((_, limit)) = draft.limits.get_mut(index)
            {
                limit.set_mode(mode, window, cx);
                cx.notify();
            }
        }
    }
}
