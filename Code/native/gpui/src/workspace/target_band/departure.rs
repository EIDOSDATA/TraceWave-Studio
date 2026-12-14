//! @brief 목표와 설계의 기존 값 및 미적용 입력을 확인한 뒤 요청한 이동을 이어 간다.

mod actions;
mod decision;
mod panel;

use gpui::{Context, FocusHandle, Pixels, Point, Window};
use serde_json::Value;
use uuid::Uuid;

use super::{Pane, Workspace, project_field, rows};
use crate::workspace::input_review::{Comparison, Editor, Owner};
use crate::workspace::job_view::JobDock;

/// @brief 확인을 열 때 요청한 이동과 저장 조건을 끝까지 유지한다.
#[derive(Clone, Copy)]
pub(in crate::workspace) enum TargetDeparture
{
    Dismiss,
    Navigate(Pane),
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
    removal: Option<String>,
    comparisons: Vec<Comparison>,
    focus: FocusHandle,
    return_focus: FocusHandle,
    offset: Point<Pixels>,
    editor_applied: bool,
    applied: bool,
    error: Option<String>,
}

impl PendingTargetInput
{
    /// @brief 도형과 속성 편집기가 원래 수행하는 저장은 확인 후 다시 요청하지 않는다.
    fn editor_saves(&self) -> bool
    {
        self.owner.is_some_and(|owner| matches!(owner.editor, Editor::GeometryProperties | Editor::Drawing))
    }

    /// @brief 실제 적용 전인 초안에만 버리기를 제공한다.
    fn can_discard(&self) -> bool
    {
        !self.applied && !self.editor_applied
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
    fn description(self) -> &'static str
    {
        match self
        {
            Self::Dismiss => "편집을 닫기 전에 변경 내용을 확인하십시오.",
            Self::Navigate(_) | Self::ExpandDock(_) | Self::SelectDockJob(_) => "다른 작업 화면으로 이동하기 전에 변경 내용을 확인하십시오.",
            Self::OriginalProject => "원래 프로젝트로 돌아가기 전에 변경 내용을 확인하십시오.",
            Self::CloseWindow => "TraceWave Studio를 닫기 전에 변경 내용을 확인하십시오.",
        }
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
                self.compact_design.show_properties();
                self.error = Some("한글 조합을 확정하거나 취소한 뒤 변경 내용을 확인하십시오.".to_owned());
                draft.focus.focus(window, cx);
                cx.notify();
                return true;
            }
            Some(draft)
        }
        else
        {
            None
        };
        let mut removal = None;
        let (owner, title, comparisons, return_focus, editor_applied, error) = if let Some(draft) = design
        {
            (Some(draft.owner), draft.title, draft.comparisons, draft.focus, draft.applied, None)
        }
        else
        {
            let Some(band) = self.target_band.as_ref().filter(|_| self.pane == Pane::TargetBand) else
            {
                return false;
            };
            let Some(draft) = &band.draft else
            {
                return false;
            };
            let saved = if draft.compares_saved_target()
            {
                band.report.as_ref().map_or(&Value::Null, |value| &value["selection"]["fields"])
            }
            else
            {
                &Value::Null
            };
            let (comparisons, error) = match draft.changes(cx)
            {
                Ok((updated,reason)) => (compare_fields(saved,&updated,&reason),None),
                Err(error) => (draft.incomplete_fields(saved, cx), Some(error.to_string())),
            };
            if comparisons.is_empty() && error.is_none()
            {
                return false;
            }
            removal = draft.removal_target();
            (None, "목표".to_owned(), comparisons, draft.review_focus(cx), false, error)
        };
        let focus = cx.focus_handle().tab_index(70).tab_stop(true);
        focus.focus(window, cx);
        self.target_departure = Some(PendingTargetInput
        {
            token: Uuid::new_v4(),
            action,
            owner,
            title,
            removal,
            comparisons,
            focus,
            return_focus,
            offset: self.scroll.offset(),
            editor_applied,
            applied: false,
            error,
        });
        self.scroll.set_offset(Default::default());
        cx.notify();
        true
    }
}

/// @brief 목표 비교에서 기존의 값 유형과 사용자 사유를 보존한다.
fn compare_fields(saved: &Value, updated: &Value, reason: &str) -> Vec<(String,String,String)>
{
    let mut result = Vec::new();
    if let Some(values) = updated.as_object()
    {
        for (key, value) in values
        {
            let field = project_field(saved,key);
            if &field["value"] == value
            {
                continue;
            }
            let name = field["label"].as_str().unwrap_or(if key == "name" {"목표 이름"} else {key});
            result.push((name.to_owned(),display(field,&field["value"]),display(field,value)));
        }
    }
    if !reason.is_empty()
    {
        result.push(("변경 사유".to_owned(),"—".to_owned(),reason.to_owned()));
    }
    result
}

/// @brief 목표 선택지에 대응하는 표시명을 사용한다.
fn display(field: &Value, value: &Value) -> String
{
    if let Some(choice) = rows(&field["choices"]).iter().find(|item| &item["value"] == value)
        && let Some(name) = choice["label"].as_str()
    {
        return name.to_owned();
    }
    match value
    {
        Value::Null => "미정".to_owned(),
        Value::String(text) if text.is_empty() => "미정".to_owned(),
        Value::String(text) => text.clone(),
        _ => value.to_string(),
    }
}
