//! @brief 실행 전 검사의 독립 손실 차단 사유를 같은 저장 조건의 기록 위치에 연결한다.

use super::{ConditionsView, Context, Div, MeshPreview, Pane, Value, Window, Workspace, control, label, rows, uuid};
use super::super::Section;
use gpui::{AccessibleAction, div, prelude::*};
use std::rc::Rc;
use uuid::Uuid;

#[cfg(test)]
mod tests;

/// @brief 같은 조건을 다시 검사해도 이전 검사 화면에서 받은 명령은 재사용하지 않는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LossLink
{
    revision: Uuid,
    condition: Uuid,
    request: Uuid,
}

/// @brief 선택 조건의 저장 설정과 실제 차단 진단이 모두 독립 손실을 가리킬 때만 연결한다.
fn loss_link(revision: Uuid, selected: &Value, preview: &MeshPreview) -> Option<LossLink>
{
    let MeshPreview::Ready { request, condition, report, .. } = preview else
    {
        return None;
    };
    if uuid(&report["revision_id"]) != Some(revision) || uuid(&selected["id"]) != Some(*condition)
        || !selected["settings"]["power_balance"].is_object() || report["model"].is_object()
    {
        return None;
    }
    rows(&report["blocking_diagnostics"]).iter().any(|issue|
    {
        issue["code"] == "E_UNSUPPORTED" && issue["details"]["field_path"] == "settings.power_balance"
    }).then_some(LossLink { revision, condition: *condition, request: *request })
}

impl ConditionsView
{
    /// @brief 열린 편집기나 저장 대기 중인 변경을 가리지 않고 현재 선택만 사용한다.
    fn current_loss_link(&self) -> Option<LossLink>
    {
        if self.error.is_some() || self.creation.is_open() || self.editing_conditions() || self.pending.is_some()
        {
            return None;
        }
        let id = self.selected?;
        let selected = rows(&self.report["saved"]).iter().find(|row| uuid(&row["id"]) == Some(id))?;
        loss_link(self.revision()?, selected, self.preview.as_ref()?)
    }

    /// @brief 진단과 이동 명령을 함께 표시하고 포인터와 접근성 명령의 대상을 동일하게 검사한다.
    pub(super) fn loss_action(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let link = self.current_loss_link()?;
        let activate = Rc::new(cx.listener(move |view, _: &(), window, cx|
        {
            view.open_blocked_loss(link, window, cx);
        }));
        let click = activate.clone();
        let command = control("solver-input-loss", "독립 손실 조건 확인", 35)
            .on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx));
        let explanation = label("solver-input-loss-reason",
            "현재 PCB 해석은 유전체와 도체의 독립 손실 적분을 지원하지 않습니다.".to_owned());
        Some(div().min_w_0().child(div().id(format!("solver-loss-link-{}", link.request))
            .flex().flex_wrap().items_center().gap_2()
            .child(self.review.loss.track(command)).child(explanation)))
    }
}

impl Workspace
{
    /// @brief 검사에서 지정한 조건을 다시 읽은 후 저장값을 바꾸지 않고 기록과 편집 단추를 함께 노출한다.
    fn open_blocked_loss(&mut self, link: LossLink, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.pane != Pane::SolverReview || self.has_input_review()
            || self.project.head() != link.revision || self.project.saved_revision() != link.revision
        {
            return;
        }
        let Some(view) = &self.conditions else
        {
            return;
        };
        if view.current_loss_link() != Some(link) || !view.review.loss.handle().is_rendered(window)
        {
            return;
        }
        self.open_solver_conditions(window, cx);
        if self.pane == Pane::Conditions && let Some(view) = &mut self.conditions
            && view.current_loss_link() == Some(link)
        {
            view.section = Section::Output;
            view.loss_focus.focus_after_layout(&self.scroll, window, cx);
            cx.notify();
        }
    }
}
