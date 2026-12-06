//! @brief 선택한 저장 조건의 실행 전 준비를 시작하고 실제 작업 참조와 준비 결과를 표시한다.

use super::{Workspace, control, label, rows, shown, table_with_spans, text, uuid};
use crate::workspace::scroll_focus;
use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*};
use serde_json::Value;
use tracewave_core::Error;
use uuid::Uuid;

enum Status
{
    Working { command: Uuid, name: String },
    Ready(Value),
    Failed(String),
}

pub(super) struct PreparationView
{
    status: Option<Status>,
    start: FocusHandle,
    jobs: FocusHandle,
    start_anchor: ScrollAnchor,
    jobs_anchor: ScrollAnchor,
    _scroll: [Subscription; 2],
}

impl PreparationView
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let start = cx.focus_handle().tab_index(98).tab_stop(true);
        let jobs = cx.focus_handle().tab_index(99).tab_stop(true);
        let start_anchor = ScrollAnchor::for_handle(scroll.clone());
        let jobs_anchor = ScrollAnchor::for_handle(scroll.clone());
        let reveal = [scroll_focus(&start, &start_anchor, window, cx), scroll_focus(&jobs, &jobs_anchor, window, cx)];
        Self { status: None, start, jobs, start_anchor, jobs_anchor, _scroll: reveal }
    }

    pub(super) fn render(&self, may_start: bool, cx: &mut Context<Workspace>) -> Div
    {
        let working = matches!(self.status, Some(Status::Working { .. }));
        let pane = div().flex().flex_col().gap_2().when(may_start && !working, |pane| {
            pane.child(div().id("solver-prepare-start-anchor").anchor_scroll(Some(self.start_anchor.clone())).flex()
                .child(control("solver-prepare-start", "실행 전 확인", 98).track_focus(&self.start)
                    .on_click(cx.listener(|view, _, _, cx| view.start_condition_preparation(cx)))))
        });
        match &self.status
        {
            None => pane,
            Some(Status::Working { name, .. }) =>
            {
                let message = format!("{name} · 분석 계획과 CSXCAD 입력 준비 중");
                pane.child(div().id("solver-prepare-working").accessibility_id("solver-prepare-working").role(Role::Status)
                    .aria_label(message.clone()).child(message))
            }
            Some(Status::Ready(report)) => pane.child(self.ready(report, cx)),
            Some(Status::Failed(error)) => pane.child(div().id("solver-prepare-failed").accessibility_id("solver-prepare-failed")
                .role(Role::Alert).aria_label(error.clone()).child(error.clone())),
        }
    }

    fn ready(&self, report: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let data = [
            ("snapshot", "스냅샷", text(&report["snapshot"]["snapshot_id"])),
            ("plan", "분석 계획", text(&report["analysis_plan"]["plan_id"])),
            ("prepared", "준비 계획", text(&report["prepared_plan"]["prepared_plan_id"])),
            ("job", "준비 작업", text(&report["prepare_job"])),
        ].into_iter().map(|(id, title, value)| (format!("solver-prepare-{id}"), vec![title.to_owned(), value.to_owned()])).collect();
        let message = format!("{} · 개정 {} · 급전 {}의 입력 준비 완료",
            text(&report["condition_name"]), text(&report["revision_id"]), shown(&report["mesh_statistics"]["port_excitations"], "개"));
        div().flex().flex_col().gap_2()
            .child(div().id("solver-prepare-ready").accessibility_id("solver-prepare-ready").role(Role::Status)
                .aria_label(message.clone()).child(message))
            .child(table_with_spans("solver-preparation-references", "봉인 준비 입력", &["참조", "ID"], &[2, 5], data))
            .child(label("solver-prepare-report-sha", format!("준비 보고서 SHA-256 {}", text(&report["preparation_artifact"]["sha256"]))))
            .child(div().id("solver-prepare-job-anchor").anchor_scroll(Some(self.jobs_anchor.clone())).flex()
                .child(control("solver-prepare-jobs", "작업 기록 보기", 99).track_focus(&self.jobs)
                    .on_click(cx.listener(|view, _, window, cx| view.open_jobs(window, cx)))))
    }
}

fn failure(error: &Error) -> String
{
    if let Error::Diagnostic { details, .. } = error
    {
        if let Some(reason) = details["reason"].as_str()
        {
            return format!("{error} · {reason}");
        }
    }
    if let Error::FieldContext { path, .. } = error
    {
        return format!("{error} · {path}");
    }
    error.to_string()
}

impl Workspace
{
    fn start_condition_preparation(&mut self, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        if matches!(view.preparation.status, Some(Status::Working { .. }))
        {
            return;
        }
        let Some((revision, condition)) = view.revision().zip(view.selected) else
        {
            return;
        };
        let Some(record) = rows(&view.report["saved"]).iter().find(|row| uuid(&row["id"]) == Some(condition)) else
        {
            return;
        };
        let name = text(&record["name"]).to_owned();
        let command = Uuid::new_v4();
        let pending = match self.project.begin_desktop_solver_preparation(revision, condition, command)
        {
            Ok(pending) => pending,
            Err(error) =>
            {
                view.preparation.status = Some(Status::Failed(failure(&error)));
                cx.notify();
                return;
            }
        };
        view.preparation.status = Some(Status::Working { command, name });
        cx.spawn(async move |entity, cx| {
            let plan = cx.background_executor().spawn(async move { pending.compute() }).await;
            let _ = entity.update(cx, |workspace, cx| {
                let Some(view) = &mut workspace.conditions else
                {
                    return;
                };
                if !matches!(view.preparation.status, Some(Status::Working { command: active, .. }) if active == command)
                {
                    return;
                }
                let result = plan.and_then(|plan| workspace.project.publish_desktop_solver_preparation(plan));
                view.preparation.status = Some(match result
                {
                    Ok(report) => Status::Ready(report),
                    Err(error) => Status::Failed(failure(&error)),
                });
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
}
