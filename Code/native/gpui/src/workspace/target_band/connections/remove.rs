//! @brief 삭제할 기대 연결과 변경 사유를 확인하고 원본 전체를 이력에 남긴다.

use super::{Applied, Workspace, control, label, rows, section_title, text, uuid};
use crate::note::Note;
use gpui::{Context, Div, Entity, Role, Window, div, prelude::*};
use tracewave_core::Error;
use uuid::Uuid;

pub(super) struct Removal
{
    record: Uuid,
    command: Uuid,
    name: String,
    reason: Entity<Note>,
}

impl Removal
{
    fn new(record: Uuid, name: &str, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let reason = cx.new(|cx| Note::new("connection-remove-reason", "삭제 사유", cx).with_tab_index(73));
        reason.read(cx).focus.clone().focus(window, cx);
        Self { record, command: Uuid::new_v4(), name: name.to_owned(), reason }
    }

    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        div().w_full().flex().flex_col().gap_2().child(section_title("기대 연결 삭제"))
            .child(label("connection-remove-target", format!("{} · {}", self.name, self.record)))
            .child(self.reason.clone())
            .when_some(error, |panel, error| panel.child(div().id("connection-remove-error").accessibility_id("connection-remove-error")
                .role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())))
            .child(div().flex().gap_2()
                .child(control("connection-remove-apply", "기대 연결 삭제 적용", 74)
                    .on_click(cx.listener(|view, _, window, cx| view.apply_connection_removal(window, cx))))
                .child(control("connection-remove-cancel", "취소", 75)
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_connection_removal(window, cx)))))
    }
}

impl Workspace
{
    pub(super) fn begin_connection_removal(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
        {
            let record = view.selected.and_then(|id| rows(&view.report["records"]).iter()
                .find(|row| uuid(&row["id"]) == Some(id)).map(|row| (id, row)));
            if let Some((id, record)) = record
            {
                view.removal = Some(Removal::new(id, text(&record["name"]), window, cx));
                view.error = None;
                self.scroll.set_offset(Default::default());
                cx.notify();
            }
        }
    }

    fn apply_connection_removal(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
        {
            let result = (|| {
                let draft = view.removal.as_ref().ok_or(Error::Conflict("삭제할 기대 연결을 확인하십시오."))?;
                let saved = uuid(&view.report["revision_id"]).ok_or(Error::Integrity("기대 연결의 저장 개정이 없습니다."))?;
                let reason = draft.reason.read(cx).committed_value().ok_or(Error::Conflict("삭제 사유의 문자 조합을 완료하십시오."))?;
                let receipt = self.project.remove_desktop_connection(saved, draft.record, draft.command, reason)?;
                Ok::<_, Error>(Applied { revision: receipt.new_revision, record: draft.record, removed: true })
            })();
            match result
            {
                Ok(pending) =>
                {
                    view.removal = None;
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

    fn cancel_connection_removal(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
        {
            view.removal = None;
            view.error = None;
            view.remove_focus.focus(window, cx);
            self.scroll.set_offset(Default::default());
            cx.notify();
        }
    }
}
