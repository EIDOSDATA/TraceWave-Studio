//! @brief 목표와 설계의 기존 값 및 미적용 입력을 확인한 뒤 요청한 이동을 이어 간다.

mod actions;
mod comparison;
mod decision;
mod panel;
mod revision;
mod scroll;

use comparison::compare_fields;
use gpui::{Context, FocusHandle, Pixels, Point, ScrollHandle, Window};
use uuid::Uuid;

use super::{Pane, Workspace};
use crate::workspace::input_review::{Comparison, Editor, Owner};
use crate::workspace::job_view::JobDock;

/// @brief 확인을 열 때 요청한 이동과 저장 조건을 끝까지 유지한다.
#[derive(Clone, Copy)]
pub(in crate::workspace) enum TargetDeparture
{
    Dismiss,
    Navigate(Pane),
    Matching,
    Literature,
    PcbImport,
    ExpandDock(JobDock),
    SelectDockJob(Uuid),
    OriginalProject,
    CloseWindow,
}

/// @brief 검토 중 입력의 소유자와 원래 초점, 스크롤 및 적용·저장 진행 상태를 분리한다.
pub(in crate::workspace) struct PendingTargetInput
{
    token: Uuid,
    action: TargetDeparture,
    owner: Option<Owner>,
    title: String,
    object_id: Option<Uuid>,
    route: Option<String>,
    removal: Option<String>,
    comparisons: Vec<Comparison>,
    focus: FocusHandle,
    return_focus: FocusHandle,
    offset: Point<Pixels>,
    body_scroll: ScrollHandle,
    editor_applied: bool,
    applied_revision: Option<Uuid>,
    error: Option<String>,
    save_advice: Option<&'static str>,
}

impl PendingTargetInput
{
    /// @brief 도형, 속성 및 규칙 한계 편집기가 이미 수행한 저장은 확인 후 다시 요청하지 않는다.
    fn editor_saves(&self) -> bool
    {
        self.owner.is_some_and(|owner| matches!(owner.editor, Editor::GeometryProperties | Editor::Drawing | Editor::RuleQuantity))
    }

    /// @brief 보조 기술에도 적용한 개정과 버릴 수 있는 초안을 구별해 알린다.
    pub(in crate::workspace) fn accessible_title(&self) -> &'static str
    {
        if self.can_discard()
        {
            "미적용 입력 확인"
        }
        else
        {
            "적용한 개정 확인"
        }
    }

    /// @brief 실제 적용 전인 초안에만 버리기를 제공한다.
    fn can_discard(&self) -> bool
    {
        self.applied_revision.is_none() && !self.editor_applied
    }
}

impl TargetDeparture
{
    /// @brief 창과 프로젝트 자체를 닫을 때는 적용한 개정까지 저장한다.
    fn saves_before_leaving(self) -> bool
    {
        matches!(self,Self::CloseWindow | Self::OriginalProject)
    }

    /// @brief 요청한 목적지를 확인 화면에 표시한다.
    fn description(self) -> String
    {
        match self
        {
            Self::Dismiss => "편집을 닫기 전에 변경 내용을 확인하십시오.",
            Self::Navigate(pane) => return format!("{} 화면으로 이동하기 전에 변경 내용을 확인하십시오.", pane.title()),
            Self::ExpandDock(JobDock::Jobs) => "작업을 펼치기 전에 변경 내용을 확인하십시오.",
            Self::ExpandDock(JobDock::Events) => "로그를 펼치기 전에 변경 내용을 확인하십시오.",
            Self::ExpandDock(JobDock::Problems) => "문제를 펼치기 전에 변경 내용을 확인하십시오.",
            Self::SelectDockJob(id) => return format!("작업 {id}을 열기 전에 변경 내용을 확인하십시오."),
            Self::Matching => "외부 정합망을 열기 전에 변경 내용을 확인하십시오.",
            Self::Literature => "문헌 후보를 열기 전에 변경 내용을 확인하십시오.",
            Self::PcbImport => "PCB 및 CAM 원문을 가져오기 전에 변경 내용을 확인하십시오.",
            Self::OriginalProject => "원래 프로젝트로 돌아가기 전에 변경 내용을 확인하십시오.",
            Self::CloseWindow => "TraceWave Studio를 닫기 전에 변경 내용을 확인하십시오.",
        }.to_owned()
    }
}

impl Workspace
{
    /// @brief 창 닫기와 도크 이동 시 해석 조건·목표·설계의 미적용 입력을 먼저 확인한다.
    pub(in crate::workspace) fn request_target_departure(
        &mut self, action: TargetDeparture, window: &mut Window, cx: &mut Context<Self>,
    ) -> bool
    {
        if self.target_departure.is_some()
        {
            return true;
        }
        if self.pane == Pane::Conditions && !self.can_leave_band_adoption(window, cx)
        {
            return true;
        }
        let design = if let Some(draft) = self.design_review(cx)
        {
            if draft.composing
            {
                let message = "한글 조합을 확정하거나 취소한 뒤 변경 내용을 확인하십시오.".to_owned();
                if self.pane == Pane::Conditions && let Some(view) = &mut self.conditions
                {
                    view.show_input_error(message);
                }
                else if draft.owner.editor == Editor::RuleQuantity
                {
                    self.show_rule_quantity_error(message);
                }
                else
                {
                    self.compact_design.show_properties();
                    self.error = Some(message);
                }
                draft.focus.focus(window, cx);
                cx.notify();
                return true;
            }
            Some(draft)
        }
        else
        {
            if self.pane == Pane::Conditions && !matches!(action, TargetDeparture::Dismiss)
                && let Some(view) = &mut self.conditions
            {
                view.leave_unchanged(cx);
            }
            None
        };
        let mut removal = None;
        let mut object_id = None;
        let mut applied_revision = None;
        let (owner, title, comparisons, return_focus, editor_applied, error) = if let Some(draft) = design
        {
            if draft.owner.editor == Editor::RuleQuantity
            {
                self.renew_rule_controls();
            }
            else if draft.owner.editor == Editor::GeometryProperties && let Some(editor) = &mut self.geometry_properties
            {
                editor.renew_property_review();
            }
            else if matches!(draft.owner.editor, Editor::PortConditions | Editor::PortExcitation | Editor::PortTerminals | Editor::PortRegion)
                && let Some(ports) = &mut self.port_view
            {
                ports.renew_port_controls();
            }
            if draft.owner.editor == Editor::ObjectName
            {
                object_id = Some(draft.owner.object);
            }
            (Some(draft.owner), draft.title, draft.comparisons, draft.focus, draft.applied, None)
        }
        else if let Some(band) = self.band_review(cx)
        {
            removal = band.details.removal;
            (None, band.details.title, band.details.rows, band.focus, false, band.details.error)
        }
        else if let Some(details) = self.leaving_revision(action)
        {
            let focus = match (&self.previous, action)
            {
                (Some(original), TargetDeparture::OriginalProject) => original.return_focus(),
                _ => window.focused(cx).unwrap_or_else(|| cx.focus_handle()),
            };
            applied_revision = Some(self.project.head());
            object_id = details.object_id;
            removal = details.removal;
            (None, details.title, details.rows, focus, true, details.error)
        }
        else
        {
            return false;
        };
        let route = match (&self.previous, action)
        {
            (Some(original), TargetDeparture::OriginalProject) => Some(original.route(&self.title)),
            _ => None,
        };
        let focus = cx.focus_handle().tab_index(70).tab_stop(true);
        focus.focus(window, cx);
        self.target_departure = Some(PendingTargetInput
        {
            token: Uuid::new_v4(),
            action,
            owner,
            title,
            object_id,
            route,
            removal,
            comparisons,
            focus,
            return_focus,
            offset: self.scroll.offset(),
            body_scroll: ScrollHandle::new(),
            editor_applied,
            applied_revision,
            error,
            save_advice: None,
        });
        self.scroll.set_offset(Default::default());
        cx.notify();
        true
    }
}
