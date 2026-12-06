//! @brief 기대 연결 초안, 공용 적용과 저장 개정 갱신을 이어 준다.

use super::{Connections, Draft, Workspace, rows, uuid, PAGE};
use gpui::{Context, FocusHandle, Window};
use serde_json::Value;
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

impl Connections
{
    pub(in crate::workspace::target_band) fn editing(&self) -> bool
    {
        self.draft.is_some() || self.pending.is_some()
    }

    pub(in crate::workspace::target_band) fn applied(&self) -> Option<Uuid>
    {
        self.pending.map(|(revision, _)| revision)
    }

    pub(in crate::workspace::target_band) fn save_focus(&self) -> FocusHandle
    {
        self.edit_focus.clone()
    }

    pub(in crate::workspace::target_band) fn refresh_saved(&mut self, project: &Project, saved: Uuid) -> Result<()>
    {
        let report = project.desktop_saved_connections(saved)?;
        let record = self.pending.map(|(_, record)| record);
        let records = rows(&report["records"]);
        let index = records.iter().position(|row| uuid(&row["id"]) == record).unwrap_or_default();
        self.selected = records.get(index).and_then(|row| uuid(&row["id"]));
        self.offset = (index / PAGE) * PAGE;
        self.report = report;
        self.pending = None;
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

    pub(super) fn apply_connection_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
        {
            let result = (|| {
                let draft = view.draft.as_ref().ok_or(Error::Conflict("열린 기대 연결 초안이 없습니다."))?;
                let saved = uuid(&view.report["revision_id"]).ok_or(Error::Integrity("기대 연결의 저장 개정이 없습니다."))?;
                let (values, reason) = draft.changes(cx)?;
                let receipt = self.project.apply_desktop_connection(saved, draft.record, draft.command, &values, &reason)?;
                let record = draft.record.or_else(|| receipt.changed_ids.first().copied())
                    .ok_or(Error::Integrity("적용한 기대 연결의 규칙 ID가 없습니다."))?;
                Ok::<_, Error>((receipt.new_revision, record))
            })();
            match result
            {
                Ok(pending) =>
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

    pub(super) fn cancel_connection_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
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

    pub(super) fn pick_connection_side(&mut self, side: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.connection_draft_mut()
        {
            draft.pick_side(side, window, cx);
            self.scroll.set_offset(Default::default());
            cx.notify();
        }
    }

    pub(super) fn close_connection_picker(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.connection_draft_mut()
        {
            draft.close_picker(window, cx);
            self.scroll.set_offset(Default::default());
            cx.notify();
        }
    }

    pub(super) fn set_connection_object(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.connection_draft_mut()
        {
            draft.set_object(id, window, cx);
            self.scroll.set_offset(Default::default());
            cx.notify();
        }
    }

    pub(super) fn set_connection_kind(&mut self, kind: &str, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.connection_draft_mut()
        {
            draft.set_kind(kind);
            cx.notify();
        }
    }
}
