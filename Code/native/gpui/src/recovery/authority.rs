//! @brief 응답을 받지 못한 편집의 명령 ID로 기록자 영수증을 조회한다.

use gpui::{Context, Div, Entity, KeyDownEvent, Role, Window, div, prelude::*};
use std::path::Path;
use tracewave_core::DesktopEditAuthority;
use uuid::Uuid;

use crate::note::Note;
use super::{Studio, control, label, section_title};

pub(super) struct EditAuthority
{
    query: Entity<Note>,
    pending: Option<Uuid>,
    result: Option<Result<DesktopEditAuthority,String>>,
}

impl EditAuthority
{
    pub(super) fn render(&self, path: &Path, cx: &mut Context<Studio>) -> Div
    {
        let result = self.result.as_ref().filter(|report| match report
        {
            Ok(report) => self.query.read(cx).value().trim().parse::<Uuid>() == Ok(report.command),
            Err(_) => true,
        });
        div().w_full().flex().flex_col().gap_3()
            .on_key_down(cx.listener(|studio, event: &KeyDownEvent, window, cx| {
                let Some(view) = studio.recovery.as_ref().and_then(|recovery| recovery.authority.as_ref()) else
                {
                    return;
                };
                let input = view.query.read(cx);
                if input.committed_value().is_none()
                {
                    return;
                }
                match event.keystroke.key.as_str()
                {
                    "escape" => studio.close_edit_authority(window,cx),
                    "enter" if input.focus.is_focused(window) => studio.lookup_edit_authority(cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(section_title("요청 결과 확인"))
            .child(label("edit-authority-path",crate::recent_projects::display_path(path)))
            .child(self.query.clone())
            .child(div().flex().flex_wrap().gap_2()
                .child(control("edit-authority-read","상태 다시 확인",8)
                    .on_click(cx.listener(|studio, _, _, cx| studio.lookup_edit_authority(cx))))
                .child(control("edit-authority-back","저장본과 복구 후보로 돌아가기",9)
                    .on_click(cx.listener(|studio, _, window, cx| studio.close_edit_authority(window,cx)))))
            .when(self.pending.is_some(), |panel| panel.child(status("프로젝트 기록 확인 중",false)))
            .when_some(result, |panel, result| panel.child(match result
            {
                Ok(report) => report_rows(report),
                Err(error) => div().child(status(error,true)),
            }))
    }
}

impl Studio
{
    /// @brief 선택한 프로젝트에서 원래 명령 ID를 입력할 수 있도록 한다.
    pub(super) fn open_edit_authority(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(recovery) = self.recovery.as_mut().filter(|view| view.report.is_some() && !view.loading)
        {
            let query = cx.new(|cx| Note::new("edit-authority-command","편집 명령 ID",cx).with_tab_index(7));
            query.read(cx).focus.clone().focus(window,cx);
            recovery.authority = Some(EditAuthority {query, pending:None, result:None});
            cx.notify();
        }
    }

    fn close_edit_authority(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(recovery) = &mut self.recovery
        {
            recovery.authority = None;
            recovery.authority_focus.focus(window,cx);
            cx.notify();
        }
    }

    /// @brief 최신 기록을 배경에서 검증하고 같은 조회의 결과만 표시한다.
    fn lookup_edit_authority(&mut self, cx: &mut Context<Self>)
    {
        let Some(recovery) = &mut self.recovery else
        {
            return;
        };
        let (Some((path,_)),Some(view)) = (&recovery.report,&mut recovery.authority) else
        {
            return;
        };
        if view.pending.is_some()
        {
            return;
        }
        let Some(value) = view.query.read(cx).committed_value() else
        {
            return;
        };
        let Ok(command) = value.trim().parse::<Uuid>() else
        {
            view.result = Some(Err("편집 요청에 사용한 명령 UUID를 입력하십시오.".to_owned()));
            cx.notify();
            return;
        };
        let path = path.clone();
        let request = Uuid::new_v4();
        view.pending = Some(request);
        view.result = None;
        cx.spawn(async move |entity, cx| {
            let report = cx.background_executor().spawn(async move {
                DesktopEditAuthority::read(&path,command).map_err(|error| error.to_string())
            }).await;
            let _ = entity.update(cx, |studio, cx| {
                if let Some(view) = studio.recovery.as_mut().and_then(|recovery| recovery.authority.as_mut())
                    .filter(|view| view.pending == Some(request))
                {
                    view.pending = None;
                    view.result = Some(report);
                    cx.notify();
                }
            });
        }).detach();
        cx.notify();
    }
}

fn report_rows(report: &DesktopEditAuthority) -> Div
{
    div().flex().flex_col().gap_2()
        .child(status(if report.receipt.is_some() {"편집 영수증 확인"} else {"기록에서 해당 명령의 영수증을 찾을 수 없습니다."},false))
        .child(label("edit-authority-identity",format!("명령 ID {}",report.command)))
        .child(label("edit-authority-project",format!("프로젝트 ID {}",report.project)))
        .child(label("edit-authority-saved",format!("저장 개정 {}",report.saved)))
        .child(label("edit-authority-head",format!("현재 등록 개정 {}",report.head)))
        .when_some(report.receipt.as_ref(), |panel, receipt| panel
            .child(label("edit-authority-applied",format!("접수 개정 {}",receipt.revision)))
            .child(label("edit-authority-input",format!("입력 개정 {}",receipt.parents.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "))))
            .child(label("edit-authority-objects",format!("변경 객체 {}개",receipt.changes)))
            .child(label("edit-authority-sha",format!("접수 개정 정규 SHA-256 {}",receipt.revision_hash)))
            .child(label("edit-authority-file-sha",format!("접수 개정 파일 SHA-256 {}",receipt.file_hash)))
            .when_some(receipt.template_instance, |panel, id| panel.child(label("edit-authority-template",format!("템플릿 인스턴스 {id}")))))
}

fn status(message: &str, failed: bool) -> impl IntoElement
{
    div().id("edit-authority-status").accessibility_id("edit-authority-status")
        .role(if failed {Role::Alert} else {Role::Status}).aria_label(message.to_owned()).child(message.to_owned())
}
