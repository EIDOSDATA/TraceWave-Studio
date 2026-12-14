//! @brief 작업 영역에서 이미 접수한 네이티브 해석의 상태와 봉인 결과를 읽는다.

use super::{Workspace, job_state_label};
use gpui::Context;
use serde_json::Value;
use std::time::Duration;
use uuid::Uuid;

pub(super) struct SolverExecution
{
    pub(super) id: Uuid,
    pub(super) status: Value,
    pub(super) error: Option<String>,
}

impl SolverExecution
{
    pub(super) fn active(&self) -> bool
    {
        matches!(self.status["state"].as_str(), Some("queued" | "preparing" | "running" | "postprocessing" | "cancel_requested"))
    }

    pub(super) fn label(&self) -> String
    {
        format!("openEMS {} · 작업 {}", job_state_label(self.status["state"].as_str()), self.id)
    }
}

impl Workspace
{
    /// @brief 프로젝트를 열 때 대기 또는 중단 복구가 필요한 기존 작업을 발견한다.
    pub(crate) fn resume_solver_execution(&mut self, cx: &mut Context<Self>)
    {
        if let Some(id) = self.project.desktop_active_solver_run()
        {
            self.watch_solver_execution(id, cx);
        }
    }

    /// @brief 다른 화면으로 이동해도 현재 작업 영역에서 접수한 작업을 진행한다.
    pub(super) fn watch_solver_execution(&mut self, id: Uuid, cx: &mut Context<Self>)
    {
        self.solver_execution = Some(match self.project.desktop_job_detail(id)
        {
            Ok(status) => SolverExecution { id, status, error: None },
            Err(error) => SolverExecution { id, status: Value::Null, error: Some(error.to_string()) },
        });
        cx.spawn(async move |entity, cx| {
            loop
            {
                cx.background_executor().timer(Duration::from_millis(125)).await;
                let active = entity.update(cx, |workspace, cx| workspace.poll_solver_execution(id, cx)).unwrap_or(false);
                if !active
                {
                    break;
                }
            }
        }).detach();
        cx.notify();
    }

    /// @brief 본창 종료 전 작업자 회수와 상태 저장을 완료하고 기록 실패를 본창에 표시한다.
    pub(crate) fn stop_solver_for_close(&mut self, cx: &mut Context<Self>) -> bool
    {
        if !crate::environment::allow_main_close(cx) || !crate::preferences::allow_main_close(cx)
        {
            return false;
        }
        match self.project.stop_desktop_solver()
        {
            Ok(()) => true,
            Err(error) =>
            {
                self.error = Some(error.to_string());
                cx.notify();
                false
            }
        }
    }

    fn poll_solver_execution(&mut self, id: Uuid, cx: &mut Context<Self>) -> bool
    {
        let Some(execution) = self.solver_execution.as_mut().filter(|execution| execution.id == id) else
        {
            return false;
        };
        match self.project.tick_desktop_solver_run(id)
        {
            Ok(status) =>
            {
                let changed = execution.status["events_cursor"] != status["events_cursor"];
                execution.status = status;
                execution.error = None;
                let active = execution.active();
                if changed
                {
                    if execution.status["state"] == "completed"
                    {
                        self.refresh_solver_datasets();
                    }
                    cx.notify();
                }
                active
            }
            Err(error) =>
            {
                execution.error = Some(error.to_string());
                cx.notify();
                false
            }
        }
    }

    /// @brief 새 완료 결과를 추가해도 설계에서 읽고 있던 곡선과 표본을 유지한다.
    pub(super) fn refresh_solver_datasets(&mut self)
    {
        if let Some(results) = &mut self.results
        {
            results.refresh_unselected_sources(&self.project);
        }
        let picked = self.selected_dataset().map(|(entry, solved)| (entry.id, solved));
        match self.project.openems_datasets()
        {
            Ok(datasets) =>
            {
                if let Some((id, true)) = picked
                {
                    self.dataset_index = datasets.iter().position(|row| row.id == id)
                        .map_or(0, |index| self.datasets.len() + index);
                }
                self.solved = datasets;
                self.solved_error = None;
                if self.selected_dataset().map(|(entry, solved)| (entry.id, solved)) != picked
                {
                    self.load_curve();
                }
            }
            Err(error) => self.solved_error = Some(error.to_string()),
        }
    }
}
