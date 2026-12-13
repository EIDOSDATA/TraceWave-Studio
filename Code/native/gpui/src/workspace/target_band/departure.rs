//! @brief 목표의 저장값과 미적용 입력을 확인한 뒤에 편집을 닫는다.

use gpui::{Context, FocusHandle, KeyDownEvent, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use uuid::Uuid;

use super::{Pane, Workspace, control, label, project_field, rows, section_title};
use crate::workspace::job_view::JobDock;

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

pub(in crate::workspace) struct PendingTargetInput
{
    action: TargetDeparture,
    comparisons: Vec<(String,String,String)>,
    focus: FocusHandle,
    return_focus: FocusHandle,
    applied: bool,
    error: Option<String>,
}

impl PendingTargetInput
{
    pub(in crate::workspace) fn render(&self, cx: &mut Context<Workspace>) -> impl IntoElement
    {
        let apply = if self.applied {"저장 후 닫기"} else if self.action.saves_before_leaving()
        {
            "적용·저장 후 닫기"
        }
        else
        {
            "적용 후 닫기"
        };
        div().id("target-review-card").w_full().max_w(gpui::rems(54.)).flex().flex_col().gap_3()
            .p_4().rounded_md().border_1().border_color(rgb(0xc4cfdb)).bg(rgb(0xf8fafc))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape"
                {
                    cx.stop_propagation();
                    view.keep_target_editing(window,cx);
                }
            }))
            .child(section_title(if self.applied {"적용한 개정을 닫기 전에 저장하십시오"} else {"적용하지 않은 입력이 있습니다"}))
            .child(label("target-review-action",self.action.description().to_owned()))
            .when(!self.comparisons.is_empty(), |view| view.child(div().id("target-review-comparison").accessibility_id("target-review-comparison")
                .role(Role::Table).aria_label("기존 값과 미적용 목표 입력")
                .aria_row_count(self.comparisons.len() + 1).aria_column_count(3)
                .flex().flex_col().gap_1()
                .child(div().id("target-review-header").role(Role::Row).w_full().flex().gap_2().p_2().bg(rgb(0xe8eff7))
                    .child(div().id("target-review-field").role(Role::ColumnHeader).aria_label("항목").w(gpui::relative(0.34)).child("항목"))
                    .child(div().id("target-review-before").role(Role::ColumnHeader).aria_label("기존 값").w(gpui::relative(0.30)).child("기존 값"))
                    .child(div().id("target-review-after").role(Role::ColumnHeader).aria_label("미적용 입력").flex_1().child("미적용 입력")))
                .children(self.comparisons.iter().enumerate().map(|(index,(name, before, after))| {
                    columns(format!("target-review-row-{index}"),name,before,after)
                }))))
            .when_some(self.error.as_ref(), |view, error| view.child(div().id("target-review-error").accessibility_id("target-review-error")
                .role(Role::Alert).aria_label(error.clone()).child(error.clone())))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("target-review-stay",if self.applied {"프로젝트로 돌아가기"} else {"계속 편집"},70)
                    .track_focus(&self.focus).on_click(cx.listener(|view, _, window, cx| view.keep_target_editing(window,cx))))
                .when(!self.applied, |actions| actions.child(control("target-review-discard","입력 버리기",71)
                    .on_click(cx.listener(|view, _, window, cx| view.resolve_target_departure(false,window,cx)))))
                .child(control("target-review-apply",apply,72)
                    .on_click(cx.listener(|view, _, window, cx| view.resolve_target_departure(true,window,cx)))))
    }
}

impl TargetDeparture
{
    fn saves_before_leaving(self) -> bool
    {
        matches!(self,Self::CloseWindow | Self::OriginalProject)
    }

    fn description(self) -> &'static str
    {
        match self
        {
            Self::Dismiss => "목표 편집을 닫기 전에 변경 내용을 확인하십시오.",
            Self::Navigate(_) | Self::ExpandDock(_) | Self::SelectDockJob(_) => "다른 작업 화면으로 이동하기 전에 변경 내용을 확인하십시오.",
            Self::OriginalProject => "원래 프로젝트로 돌아가기 전에 변경 내용을 확인하십시오.",
            Self::CloseWindow => "TraceWave Studio를 닫기 전에 변경 내용을 확인하십시오.",
        }
    }
}

impl Workspace
{
    /// @brief 창 닫기와 도크 이동에서도 해석 조건 이름을 보호하고 목표 편집의 이동 결정을 보관한다.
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
            Err(error) => (Vec::new(),Some(error.to_string())),
        };
        if comparisons.is_empty() && error.is_none()
        {
            return false;
        }
        let focus = cx.focus_handle().tab_index(70).tab_stop(true);
        focus.focus(window,cx);
        self.target_departure = Some(PendingTargetInput {
            action, comparisons, focus, return_focus:draft.review_focus(cx), applied:false, error,
        });
        self.scroll.set_offset(Default::default());
        cx.notify();
        true
    }

    fn keep_target_editing(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(pending) = self.target_departure.take()
        {
            if pending.applied
            {
                if let Some(focus) = &self.save_revision_focus
                {
                    focus.focus(window,cx);
                }
            }
            else
            {
                pending.return_focus.focus(window,cx);
            }
            cx.notify();
        }
    }

    fn resolve_target_departure(&mut self, apply: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(mut pending) = self.target_departure.take() else
        {
            return;
        };
        if apply && !pending.applied
        {
            self.apply_target_band_edit(window,cx);
            if let Some(band) = &self.target_band && band.draft.is_some()
            {
                pending.error = band.edit_error.clone();
                self.target_departure = Some(pending);
                cx.notify();
                return;
            }
            pending.applied = true;
        }
        else if !apply
        {
            self.discard_target_band_edit(window,cx);
        }
        if apply && pending.action.saves_before_leaving() && let Err(error) = self.finish_edit()
        {
            pending.error = Some(error.to_string());
            self.target_departure = Some(pending);
            cx.notify();
            return;
        }
        match pending.action
        {
            TargetDeparture::Dismiss => {}
            TargetDeparture::Navigate(pane) => self.navigate_main(pane,window,cx),
            TargetDeparture::ExpandDock(dock) => self.expand_job_dock(dock,window,cx),
            TargetDeparture::SelectDockJob(id) => self.expand_dock_job(id,window,cx),
            TargetDeparture::OriginalProject =>
            {
                if !self.block_study_exit(true, window, cx)
                {
                    self.return_to_original(cx);
                }
            }
            TargetDeparture::CloseWindow =>
            {
                if !self.block_study_exit(false, window, cx) && self.stop_solver_for_close(cx)
                {
                    window.remove_window();
                }
            }
        }
        cx.notify();
    }
}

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

fn columns(id: impl Into<gpui::SharedString>, name: &str, before: &str, after: &str) -> impl IntoElement
{
    let id = id.into();
    div().id(id.clone()).accessibility_id(id).role(Role::Row)
        .aria_label(format!("{name} · 기존 값 {before} · 미적용 입력 {after}"))
        .p_2().w_full().flex().items_start().gap_2().border_b_1().border_color(rgb(0xd0d8e3))
        .child(label(format!("{name}-label"),name.to_owned()).w(gpui::relative(0.34)))
        .child(label(format!("{name}-before"),before.to_owned()).w(gpui::relative(0.30)))
        .child(label(format!("{name}-after"),after.to_owned()).flex_1())
}
