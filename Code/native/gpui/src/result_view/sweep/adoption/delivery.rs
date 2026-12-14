//! @brief 후보 검토와 일치하는 별도 사본을 게시하고 최초 접수 영수증을 확인한다.

use super::{Draft, Workspace, alert, close, controls::trigger, focus, section_title, status, text};
use crate::workspace::control;
use gpui::{Context, Div, Role, Window, div, prelude::*, rgb};
use serde_json::{Value, json};

impl Draft
{
    pub(super) fn render_publication(&self, publication: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let receipt = &publication["receipt"];
        let found = receipt["status"] == "found";
        let name = text(&publication["input"]["name"]);
        let path = text(&publication["input"]["path"]);
        let state = if found
        {
            "새 작업 사본을 저장했습니다."
        }
        else
        {
            "새 작업 사본의 접수를 확인 중입니다."
        };
        div().w_full().flex().flex_col().gap_2()
            .child(div().id("sweep-adoption-publication").accessibility_id("sweep-adoption-publication").role(Role::Dialog)
                .aria_label("후보 채택 접수 확인").p_3().border_1().border_color(rgb(0x8298aa)).flex().flex_col().gap_3()
                .child(section_title("후보 채택 접수 확인"))
                .child(status("sweep-adoption-delivery",state.to_owned()))
                .child(status("sweep-adoption-published-copy",format!("{name} · {path}")))
                .when(found, |panel| panel.child(status("sweep-adoption-published-revision",
                    format!("저장 개정 {}",text(&receipt["response"]["revision_id"])))))
                .when(!found, |panel| panel.child(status("sweep-adoption-delivery-reason",text(&receipt["reason"]).to_owned())))
                .when_some(self.notice.as_deref(), |panel, problem| panel.child(alert("sweep-adoption-notice",problem.to_owned())))
                .child(self.delivery_actions(receipt, cx)))
    }

    fn delivery_actions(&self, receipt: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let mut row = div().flex().flex_wrap().gap_2();
        if receipt["status"] == "found"
        {
            let button = control("sweep-adoption-open-copy", "새 사본 열기", 57);
            row = row.child(trigger(button, cx, open_copy));
        }
        else
        {
            let button = control("sweep-adoption-recheck-receipt", "접수 영수증 확인", 57);
            row = row.child(trigger(button, cx, recheck));
            if receipt["status"] == "unresolved"
            {
                let retry_button = control("sweep-adoption-retry-receipt", "같은 요청 다시 보내기", 58);
                row = row.child(trigger(retry_button, cx, retry));
            }
        }
        let dismiss = control("sweep-adoption-published-close", "접수 확인 닫기", 59);
        row.child(self.controls.close.track(trigger(dismiss, cx, close_publication)))
    }
}

/// @brief 게시 뒤 사라진 생성 버튼에서 접수 확인 닫기로 초점을 옮긴다.
fn focus_delivery(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let target = workspace.update_results(|view, _|
    {
        let draft = view.sweep.adoption.as_ref()?;
        if draft.publication.is_some()
        {
            return Some(draft.controls.close.handle());
        }
        Some(draft.controls.tabs[0].handle())
    }).flatten();
    focus(target, window, cx);
}

pub(super) fn publish(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    workspace.update_results(|view,project|
    {
        let Some(draft) = &mut view.sweep.adoption else
        {
            return;
        };
        if draft.publication.is_some() || draft.confirm_discard || !draft.workspace_available
        {
            return;
        }
        let Some(hash) = draft.active_review(cx).filter(|review| review["can_apply"] == true)
            .and_then(|review| review["review_hash"].as_str()).map(str::to_owned) else
        {
            return;
        };
        let Ok(input) = draft.input(cx) else
        {
            return;
        };
        draft.notice = None;
        match project.publish_sweep_selection(&input,&hash)
        {
            Ok(response) => draft.publication = Some(confirm_publication(input,response)),
            Err(error) =>
            {
                draft.notice = Some(error.to_string());
                match project.recover_sweep_selection()
                {
                    Ok(Some(publication)) => draft.publication = Some(publication),
                    Ok(None) => draft.review_stale = true,
                    Err(error) =>
                    {
                        draft.publication = Some(json!({"input":input,"receipt":{"status":"unknown",
                            "reason":"보존한 접수 요청을 먼저 확인하십시오."}}));
                        draft.notice = Some(error.to_string());
                    }
                }
            }
        }
    });
    focus_delivery(workspace, window, cx);
}

fn confirm_publication(input: Value, response: Value) -> Value
{
    json!({"input":input,"receipt":{"status":"found","response":response}})
}

fn recheck(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    workspace.update_results(|view,project|
    {
        if let Some(draft) = &mut view.sweep.adoption
        {
            match project.recover_sweep_selection()
            {
                Ok(Some(publication)) =>
                {
                    draft.publication = Some(publication);
                    draft.notice = None;
                }
                Ok(None) => draft.notice = Some("이전에 보존한 채택 요청을 확인할 수 없습니다.".to_owned()),
                Err(error) => draft.notice = Some(error.to_string()),
            }
        }
    });
    focus_delivery(workspace, window, cx);
}

fn retry(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    workspace.update_results(|view,project|
    {
        if let Some(draft) = &mut view.sweep.adoption && let Some(publication) = &draft.publication
        {
            match project.retry_sweep_selection()
            {
                Ok(response) =>
                {
                    draft.publication = Some(confirm_publication(publication["input"].clone(),response));
                    draft.notice = None;
                }
                Err(error) => draft.notice = Some(error.to_string()),
            }
        }
    });
    focus_delivery(workspace, window, cx);
}

fn open_copy(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    if let Err(error) = workspace.open_adopted_sweep_copy(window, cx)
    {
        workspace.update_results(|view,_|
        {
            if let Some(draft) = &mut view.sweep.adoption
            {
                draft.notice = Some(format!("저장한 사본을 열 수 없습니다. {error}"));
            }
        });
        focus_delivery(workspace, window, cx);
    }
}

fn close_publication(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let can_close = workspace.update_results(|view,project|
    {
        if let Some(draft) = &mut view.sweep.adoption
            && draft.publication.as_ref().is_some_and(|publication| publication["receipt"]["status"] == "found")
            && let Err(error) = project.acknowledge_sweep_selection()
        {
            draft.notice = Some(error.to_string());
            return false;
        }
        view.sweep.recovery_available = project.recover_sweep_selection().ok().flatten().is_some();
        true
    }).unwrap_or(false);
    if can_close
    {
        close(workspace,window,cx);
    }
    else
    {
        cx.notify();
    }
}
