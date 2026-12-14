//! @brief 선택한 저장 조건의 실행 전 준비를 시작하고 실제 작업 참조와 준비 결과를 표시한다.

use super::{Workspace, control, label, rows, shown, table_with_spans, text, uuid};
use crate::workspace::{scroll_focus, solver_run::SolverExecution};
use origin::Origin;
use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*};
use serde_json::Value;
use tracewave_core::Error;
use uuid::Uuid;

mod origin;

enum Status
{
    Working { command: Uuid, name: String },
    Ready(Value),
    Failed(String),
}

pub(super) struct PreparationView
{
    origin: Option<Origin>,
    status: Option<Status>,
    submitted: Option<Uuid>,
    run_error: Option<String>,
    start: FocusHandle,
    run: FocusHandle,
    result: FocusHandle,
    jobs: FocusHandle,
    start_anchor: ScrollAnchor,
    run_anchor: ScrollAnchor,
    jobs_anchor: ScrollAnchor,
    _scroll: [Subscription; 4],
}

impl PreparationView
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let start = cx.focus_handle().tab_index(96).tab_stop(true);
        let run = cx.focus_handle().tab_index(97).tab_stop(true);
        let result = cx.focus_handle().tab_index(98).tab_stop(true);
        let jobs = cx.focus_handle().tab_index(99).tab_stop(true);
        let start_anchor = ScrollAnchor::for_handle(scroll.clone());
        let run_anchor = ScrollAnchor::for_handle(scroll.clone());
        let jobs_anchor = ScrollAnchor::for_handle(scroll.clone());
        let reveal = [scroll_focus(&start, &start_anchor, window, cx), scroll_focus(&run, &run_anchor, window, cx),
            scroll_focus(&result, &jobs_anchor, window, cx), scroll_focus(&jobs, &jobs_anchor, window, cx)];
        Self { origin: None, status: None, submitted: None, run_error: None, start, run, result, jobs,
            start_anchor, run_anchor, jobs_anchor, _scroll: reveal }
    }

    pub(super) fn render(&self, selection: Option<(Uuid, Uuid)>, execution: Option<&SolverExecution>,
        cx: &mut Context<Workspace>) -> Div
    {
        let working = matches!(self.status, Some(Status::Working { .. }));
        let status = self.origin.and_then(|origin| origin.visible(selection, self.status.as_ref()));
        let ready = matches!(status, Some(Status::Ready(_)));
        let running = execution.is_some_and(SolverExecution::active);
        let pane = div().flex().flex_col().gap_2().when(selection.is_some() && !working && !running, |pane|
        {
            pane.child(div().id("solver-prepare-start-anchor").anchor_scroll(Some(self.start_anchor.clone())).flex()
                .child(control("solver-prepare-start", "실행 전 확인", 96).track_focus(&self.start)
                    .on_click(cx.listener(move |view, _, _, cx| view.start_condition_preparation(selection, cx)))))
        });
        let pane = match status
        {
            None if working && selection.is_some() =>
            {
                pane.child(label("solver-prepare-other-working", "다른 조건의 실행 전 확인을 마치는 중입니다.".to_owned()))
            }
            None => pane,
            Some(Status::Working { name, .. }) =>
            {
                let message = format!("{name} · 분석 계획과 CSXCAD 입력 준비 중");
                pane.child(div().id("solver-prepare-working").accessibility_id("solver-prepare-working").role(Role::Status)
                    .aria_label(message.clone()).child(message))
            }
            Some(Status::Ready(report)) =>
            {
                let may_run = !running && uuid(&report["command_id"]) != self.submitted;
                pane.child(self.ready(report, may_run, cx))
            }
            Some(Status::Failed(error)) => pane.child(div().id("solver-prepare-failed").accessibility_id("solver-prepare-failed")
                .role(Role::Alert).aria_label(error.clone()).child(error.clone())),
        };
        pane.when_some(self.run_error.clone().filter(|_| ready), |pane, error|
            {
                pane.child(div().id("solver-run-admission-error").accessibility_id("solver-run-admission-error")
                    .role(Role::Alert).aria_label(error.clone()).child(error))
            })
            .when(execution.is_some() || ready, |pane|
            {
                let id = execution.map(|execution| execution.id);
                pane.child(div().id("solver-prepare-job-anchor").anchor_scroll(Some(self.jobs_anchor.clone()))
                    .flex().flex_col().gap_2()
                    .when_some(execution, |pane, execution| pane.child(self.execution(execution, cx)))
                    .child(div().flex().child(control("solver-prepare-jobs", "작업 기록 보기", 99).track_focus(&self.jobs)
                        .on_click(cx.listener(move |view, _, window, cx| {
                            if !view.can_leave_band_adoption(window, cx)
                            {
                                return;
                            }
                            if let Some(id) = id
                            {
                                view.open_solver_job(id, window, cx);
                            }
                            else
                            {
                                view.open_jobs(window, cx);
                            }
                        })))))
            })
    }

    fn ready(&self, report: &Value, may_run: bool, cx: &mut Context<Workspace>) -> Div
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
            .child(sealed_grid(report))
            .when_some(uuid(&report["command_id"]).filter(|_| may_run), |pane, request|
            {
                pane.child(div().id("solver-run-start-anchor").anchor_scroll(Some(self.run_anchor.clone()))
                    .flex().flex_col().gap_2()
                    .child(label("solver-run-budget", format!("해석 실행 시간 한도 {}", shown(&report["budget_seconds"], "초"))))
                    .child(label("solver-excitation-wall-limit", format!("급전 하나의 계산 시간 한도 {}",
                        shown(&report["excitation_wall_limit_seconds"], "초"))))
                    .child(div().flex().child(control("solver-run-start", "openEMS 해석 실행", 97).track_focus(&self.run)
                        .on_click(cx.listener(move |view, _, window, cx| view.start_condition_execution(request, window, cx))))))
            })
    }

    fn execution(&self, execution: &SolverExecution, cx: &mut Context<Workspace>) -> Div
    {
        let message = execution.label();
        let last = rows(&execution.status["events"]).last();
        let error = execution.error.as_deref().or_else(|| last.and_then(|event| event["error"]["message_ko"].as_str()));
        let result = last.filter(|_| execution.status["state"] == "completed")
            .and_then(|event| uuid(&event["operation_result"]["artifact_id"]));
        div().flex().flex_col().gap_2()
            .child(div().id("solver-run-status").accessibility_id("solver-run-status").role(Role::Status)
                .aria_label(message.clone()).child(message))
            .when_some(error.map(str::to_owned), |pane, error| {
                pane.child(div().id("solver-run-error").accessibility_id("solver-run-error")
                    .role(Role::Alert).aria_label(error.clone()).child(error))
            })
            .when_some(last.and_then(crate::workspace::job_view::solver_termination::failure), |pane, evidence| pane.child(evidence))
            .when_some(result, |pane, result| {
                pane.child(div().flex()
                    .child(control("solver-run-result", "완료 해석 결과 열기", 98).track_focus(&self.result)
                        .on_click(cx.listener(move |view, _, window, cx| {
                            if view.can_leave_band_adoption(window, cx)
                            {
                                view.open_job_result(result, window, cx);
                            }
                        }))))
            })
    }
}

/// @brief 실제 준비 계획에 들어간 격자와 작업자가 읽을 포트별 XML의 해시를 보여 준다.
fn sealed_grid(report: &Value) -> Div
{
    let grid = &report["sealed_grid"];
    let axes = super::AXES.iter().enumerate().map(|(index, (_, axis))| {
        (format!("solver-prepared-axis-{index}"), vec![format!("{axis}축"),
            shown(&grid["grid_line_counts"][index], "개"), text(&grid["faces"][index*2]).to_owned(),
            text(&grid["faces"][index*2+1]).to_owned()])
    }).collect();
    let inputs = rows(&report["native_input"]).iter().enumerate().map(|(index, input)| {
        (format!("solver-prepared-xml-{index}"), vec![format!("급전 {} XML",index+1), text(&input["sha256"]).to_owned()])
    }).collect();
    div().flex().flex_col().gap_2()
        .child(table_with_spans("solver-prepared-grid", "봉인한 격자와 여섯 경계",
            &["축", "격자선", "최소면 경계", "최대면 경계"], &[1, 2, 2, 2], axes))
        .child(label("solver-prepared-grid-sha", format!("준비 격자 SHA-256 {}", text(&grid["lines_sha256"]))))
        .child(table_with_spans("solver-prepared-xml", "포트별 네이티브 입력",
            &["입력", "SHA-256"], &[2, 7], inputs))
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
    /// @brief 이전 화면에서 지연된 실행 요청은 표시 당시의 준비 명령과 일치할 때만 전달한다.
    fn start_condition_execution(&mut self, request: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let selection = view.revision().zip(view.selected);
        let preparation = &mut view.preparation;
        let status = preparation.origin.and_then(|origin| origin.visible(selection, preparation.status.as_ref()));
        let Some(Status::Ready(report)) = status else
        {
            return;
        };
        if view.target_comparison.is_open() || view.historical.is_open()
        {
            return;
        }
        let reference = &report["prepared_plan"];
        let (Some(revision), Some(prepared), Some(hash), Some(budget), Some(command)) = (
            uuid(&report["revision_id"]), uuid(&reference["prepared_plan_id"]), reference["content_hash"].as_str(),
            report["budget_seconds"].as_f64(), uuid(&report["command_id"]),
        ) else
        {
            return;
        };
        if request != command || preparation.submitted == Some(command)
            || self.solver_execution.as_ref().is_some_and(SolverExecution::active)
            || self.project.head() != revision || self.project.saved_revision() != revision
        {
            return;
        }
        match self.project.start_desktop_solver_run(revision, prepared, hash, budget, command)
        {
            Ok(job) =>
            {
                preparation.submitted = Some(command);
                preparation.run_error = None;
                preparation.jobs.focus(window, cx);
                self.watch_solver_execution(job, cx);
            }
            Err(error) => preparation.run_error = Some(failure(&error)),
        }
        cx.notify();
    }

    /// @brief 검토한 저장 개정과 조건을 고정하고 작업 수명과 화면의 표시 여부를 분리한다.
    fn start_condition_preparation(&mut self, selection: Option<(Uuid, Uuid)>, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        if self.solver_execution.as_ref().is_some_and(SolverExecution::active)
            || matches!(view.preparation.status, Some(Status::Working { .. }))
            || view.target_comparison.is_open() || view.historical.is_open()
        {
            return;
        }
        let Some((revision, condition)) = selection else
        {
            return;
        };
        if selection != view.revision().zip(view.selected) || self.project.head() != revision
            || self.project.saved_revision() != revision
        {
            return;
        }
        let Some(record) = rows(&view.report["saved"]).iter().find(|row| uuid(&row["id"]) == Some(condition)) else
        {
            return;
        };
        if !super::output_review::supported(record)
        {
            return;
        }
        let name = text(&record["name"]).to_owned();
        view.preparation.run_error = None;
        let command = Uuid::new_v4();
        view.preparation.origin = Some(Origin { revision, condition, command });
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
