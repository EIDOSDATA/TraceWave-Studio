//! @brief 기대 연결 초안, 공용 적용과 저장 개정 갱신을 이어 준다.

use super::{Applied, Connections, Draft, Workspace, rows, uuid, PAGE};
use gpui::{Context, FocusHandle, Window};
use super::super::rule_results::LinkedForm;
use serde_json::Value;
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

impl Connections
{
    pub(in crate::workspace::target_band) fn editing(&self) -> bool
    {
        self.draft.is_some() || self.removal.is_some() || self.pending.is_some()
    }

    pub(in crate::workspace::target_band) fn applied(&self) -> Option<Uuid>
    {
        self.pending.as_ref().map(|pending| pending.revision)
    }

    pub(in crate::workspace::target_band) fn save_focus(&self) -> FocusHandle
    {
        let last_removed = self.pending.as_ref().is_some_and(|pending| pending.removed)
            && rows(&self.report["records"]).len() == 1;
        if last_removed { self.new_focus.handle() } else { self.edit_focus.handle() }
    }

    pub(in crate::workspace::target_band) fn refresh_saved(&mut self, project: &Project, saved: Uuid, preferred: Option<Uuid>) -> Result<()>
    {
        let report = project.desktop_saved_connections(saved)?;
        let record = preferred.or_else(|| self.pending.as_ref().map(|pending| pending.record));
        let records = rows(&report["records"]);
        let index = [record, self.selected].into_iter().flatten().find_map(|id| {
            records.iter().position(|row| uuid(&row["id"]) == Some(id))
        }).unwrap_or(self.offset.min(records.len().saturating_sub(1)));
        self.selected = records.get(index).and_then(|row| uuid(&row["id"]));
        self.offset = (index / PAGE) * PAGE;
        self.report = report;
        self.pending = None;
        self.verification.refresh(project);
        self.components.reset();
        self.error = None;
        Ok(())
    }
}

impl Workspace
{
    pub(super) fn begin_connection_draft(&mut self, create: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
        {
            let result = (|| {
                let saved = uuid(&view.report["revision_id"]).ok_or(Error::Integrity("기대 연결의 저장 개정이 없습니다."))?;
                let record = if create
                {
                    &Value::Null
                }
                else
                {
                    rows(&view.report["records"]).iter().find(|row| uuid(&row["id"]) == view.selected)
                        .ok_or(Error::Conflict("편집할 기대 연결을 선택하십시오."))?
                };
                let choices = self.project.desktop_connection_choices(saved)?;
                Ok::<_, Error>(Draft::new(choices, record, self.scroll.clone(), window, cx))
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

    pub(super) fn apply_connection_draft(&mut self, command: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
            && let Some(draft) = view.draft.as_mut().filter(|draft| draft.accepts_edit(command))
        {
            let result = (|| {
                let saved = uuid(&view.report["revision_id"]).ok_or(Error::Integrity("기대 연결의 저장 개정이 없습니다."))?;
                let (values, reason) = draft.changes(cx)?;
                if draft.focus_duplicate(window, cx) || draft.focus_invalid_reason(window, cx)
                {
                    return Ok(None);
                }
                let receipt = self.project.apply_desktop_connection(saved, draft.record, draft.command, &values, &reason)?;
                let record = draft.record.or_else(|| receipt.changed_ids.first().copied())
                    .ok_or(Error::Integrity("적용한 기대 연결의 규칙 ID가 없습니다."))?;
                Ok::<_, Error>(Some(Applied { revision: receipt.new_revision, record, removed: false }))
            })();
            match result
            {
                Ok(None) => view.error = None,
                Ok(Some(pending)) =>
                {
                    view.draft = None;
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

    pub(super) fn run_connection_history(&mut self, undo: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        let result = self.apply_history_edit(undo).and_then(|receipt| {
            if let Some(band) = &mut self.target_band
            {
                let rebase = band.selected().filter(|target| !receipt.changed_ids.contains(target));
                band.refresh_rule_panels(&self.project, receipt.new_revision, rebase)?;
                if let Some(view) = &mut band.connections
                {
                    view.refresh_saved(&self.project, receipt.new_revision, receipt.changed_ids.first().copied())?;
                    let focus = if undo { &view.redo_focus } else { &view.undo_focus };
                    focus.focus(window, cx);
                }
            }
            self.scroll.set_offset(Default::default());
            Ok(())
        });
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
        {
            view.error = result.err().map(|error| error.to_string());
            cx.notify();
        }
    }

    pub(super) fn cancel_connection_draft(&mut self, command: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.connection_draft_mut().is_some_and(|draft| draft.accepts_edit(command))
        {
            return;
        }
        if self.rule_results_linked_to(LinkedForm::Connection)
        {
            self.close_connections(window, cx);
            return;
        }
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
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

    fn connection_draft_mut(&mut self) -> Option<&mut Draft>
    {
        self.target_band.as_mut()?.connections.as_mut()?.draft.as_mut()
    }

    pub(super) fn pick_connection_side(&mut self, command: Uuid, side: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.connection_draft_mut() && draft.accepts_edit(command)
        {
            draft.pick_side(side, window, cx);
            self.scroll.set_offset(Default::default());
            cx.notify();
        }
    }

    pub(super) fn close_connection_picker(&mut self, request: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.connection_draft_mut() && draft.accepts_picker(request)
        {
            draft.close_picker(window, cx);
            self.scroll.set_offset(Default::default());
            cx.notify();
        }
    }

    pub(super) fn set_connection_object(&mut self, request: Uuid, id: &str, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.connection_draft_mut() && draft.accepts_picker(request)
        {
            draft.set_object(id, window, cx);
            self.scroll.set_offset(Default::default());
            cx.notify();
        }
    }

    pub(super) fn set_connection_kind(&mut self, command: Uuid, kind: &str, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.connection_draft_mut() && draft.accepts_edit(command)
        {
            draft.set_kind(kind);
            cx.notify();
        }
    }
}
