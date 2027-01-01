//! @brief 저장되지 않은 연구를 닫거나 다른 입력의 연구로 바꾸기 전에 원래 편집값을 보존한다.

use super::{Field, GridStudy, PlanStatus, Workspace, control, section_title};
use uuid::Uuid;
use gpui::{Context, Div, FocusHandle, KeyDownEvent, Role, Stateful, Window, div, prelude::*, px, rgb};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action
{
    Close,
    Replace,
    Window,
    Original,
}

pub(super) struct Decision
{
    action: Action,
    request: Uuid,
    keep: FocusHandle,
    prior: Option<FocusHandle>,
}

impl Field
{
    /// @brief 숫자로 변환하기 전의 공백과 아직 확정하지 않은 조합도 편집으로 본다.
    pub(super) fn changed(&self, cx: &Context<Workspace>) -> bool
    {
        self.entered(cx).ok() != Some(self.initial.as_str())
    }
}

impl GridStudy
{
    /// @brief 계획 확인을 마친 경우와 현재 탭에서 보이지 않는 입력도 함께 검사한다.
    fn needs_review(&self, cx: &Context<Workspace>) -> bool
    {
        match self.status
        {
            PlanStatus::Saved(_) => return false,
            PlanStatus::Checking(_) | PlanStatus::Ready { .. } => return true,
            PlanStatus::Empty => {}
        }
        let settings = &self.template["settings"];
        self.levels.len() != 1
            || self.graded_air != (settings["mesh_policy"]["kind"] == "graded_air")
            || self.fields.iter().chain(&self.levels).any(|field| field.changed(cx))
            || self.recording.changed(settings, cx)
            || self.criteria.changed(cx)
    }

    /// @brief 입력 유지가 기본 동작이며 Esc로도 이전 화면에 복귀한다.
    pub(in crate::workspace) fn decision_panel(&self, cx: &mut Context<Workspace>) -> Option<Stateful<Div>>
    {
        let decision = self.decision.as_ref()?;
        let request = decision.request;
        let discard = match decision.action
        {
            Action::Close => "초안 버리고 닫기",
            Action::Replace => "초안 버리고 새 연구 열기",
            Action::Window => "초안 버리고 프로그램 닫기",
            Action::Original => "초안 버리고 원래 프로젝트 열기",
        };
        let title = "저장하지 않은 격자 연구가 있습니다";
        let detail = format!("저장 조건 {} · 입력 개정 {}", self.name, self.revision);
        let panel = div().id("grid-study-leave").accessibility_id("grid-study-leave")
            .role(Role::Group).aria_label(title).w_full().max_w(px(600.)).flex().flex_col().gap_3()
            .rounded(px(6.)).border_1().border_color(rgb(0xd0d8e3)).bg(rgb(0xffffff)).p_4()
            .child(section_title(title))
            .child(detail)
            .child("연구 이름과 격자 수준, 기록 및 판정 기준의 변경 내용은 초안을 버리면 사라집니다.")
            .child(div().id(format!("grid-study-decision-{request}")).flex().flex_wrap().gap_2()
                .child(control("grid-study-keep", "입력 유지", 38).track_focus(&decision.keep)
                    .on_click(cx.listener(move |view, _, window, cx| view.resolve_study_departure(request, false, window, cx))))
                .child(control("grid-study-discard", discard, 39)
                    .on_click(cx.listener(move |view, _, window, cx| view.resolve_study_departure(request, true, window, cx)))))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
            {
                if event.keystroke.key == "escape"
                {
                    view.resolve_study_departure(request, false, window, cx);
                    cx.stop_propagation();
                }
            }));
        Some(div().id("grid-study-decision").flex_1().min_h_0().w_full().flex().justify_center()
            .items_start().overflow_y_scroll().p_4().bg(rgb(0xf1f4f8)).child(panel))
    }
}

impl Workspace
{
    /// @brief 창과 프로젝트 이동에도 연구 편집기와 동일한 결정을 요구한다.
    pub(in crate::workspace) fn block_study_exit(
        &mut self, original_project: bool, window: &mut Window, cx: &mut Context<Self>,
    ) -> bool
    {
        let action = if original_project
        {
            Action::Original
        }
        else
        {
            Action::Window
        };
        self.confirm_study_departure(action, window, cx)
    }

    pub(in crate::workspace) fn has_study_decision(&self) -> bool
    {
        self.grid_study.as_ref().is_some_and(|study| study.decision.is_some())
    }

    /// @brief 검토 화면이 열린 뒤에는 뒤늦게 도착한 닫기 요청이 원래 결정을 교체하지 못한다.
    pub(super) fn confirm_study_departure(
        &mut self, action: Action, window: &mut Window, cx: &mut Context<Self>,
    ) -> bool
    {
        let Some(study) = self.grid_study.as_mut() else
        {
            return false;
        };
        if study.decision.is_some()
        {
            return true;
        }
        if study.composing(cx)
        {
            study.warn_composition = true;
            cx.notify();
            return true;
        }
        if !study.needs_review(cx)
        {
            return false;
        }
        let prior = window.focused(cx);
        let keep = cx.focus_handle().tab_index(38).tab_stop(true);
        keep.focus(window, cx);
        study.decision = Some(Decision { action, request: Uuid::new_v4(), keep, prior });
        cx.notify();
        true
    }

    /// @brief 버리기를 선택했을 때만 초안을 내려놓고 보관했던 이동 경로를 실행한다.
    fn resolve_study_departure(&mut self, request: Uuid, discard: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(decision) = self.grid_study.as_mut()
            .and_then(|study| study.decision.take_if(|decision| decision.request == request)) else
        {
            return;
        };
        if !discard
        {
            if let Some(focus) = decision.prior
            {
                focus.focus(window, cx);
            }
            cx.notify();
            return;
        }
        self.grid_study = None;
        match decision.action
        {
            Action::Close => self.open_solver_review(window, cx),
            Action::Replace => self.open_grid_study(window, cx),
            Action::Original => self.return_to_original(window, cx),
            Action::Window =>
            {
                if self.stop_solver_for_close(cx)
                {
                    window.remove_window();
                }
                else if self.pane == super::Pane::GridStudy
                {
                    self.open_solver_review(window, cx);
                }
            }
        }
        cx.notify();
    }
}
