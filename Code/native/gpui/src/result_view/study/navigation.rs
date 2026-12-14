//! @brief 사례의 실제 실행과 봉인된 입력이 일치할 때만 보고서를 오간다.

use super::{Selection, StudyView, Tab, array, identity};
use crate::result_view::{Scope, workbench::command};
use crate::workspace::{Workspace, control, named_control};
use gpui::{Context, Div, div, prelude::*};
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 복귀 단추가 다른 자료나 같은 개정의 다른 해석에 이어지지 않게 한다.
pub(super) fn matching_run(report: &Value, detail: &Value, run: Uuid) -> bool
{
    let snapshot = &report["snapshot"];
    detail["source"]["kind"] == "solver" && identity(&detail["source"]["artifact_id"]) == Some(run)
        && detail["source_document_role"] == "calculation_snapshot"
        && identity(&snapshot["revision_id"]).is_some() && detail["source_revision"]["id"] == snapshot["revision_id"]
        && snapshot["content_hash"].is_string() && detail["source_revision"]["hash"] == snapshot["content_hash"]
        && array(&report["cases"]).iter().any(|case| case["phase"] == "done" && identity(&case["result_id"]) == Some(run))
}

impl StudyView
{
    /// @brief 같은 실행은 새 지문을 대조하기 전까지 마커를 보존하고 다른 실행은 초기화한다.
    pub(super) fn run_buttons(&self, cx: &mut Context<Workspace>) -> Div
    {
        let Some(Selection::Native(study)) = self.selected else
        {
            return div();
        };
        let controls = array(&self.report["cases"]).iter().zip(&self.runs).enumerate().filter_map(|(index, (case, target))|
        {
            if case["phase"] != "done"
            {
                return None;
            }
            let run = identity(&case["result_id"])?;
            let button = named_control(format!("study-open-run-{index}"),
                format!("격자 수준 {} 원본 실행 열기", index + 1), 41 + index as isize);
            Some(target.track(command(button, cx, move |view, project|
            {
                if view.tab != Tab::Studies || view.study.selected != Some(Selection::Native(study))
                    || identity(&view.study.report["cases"][index]["result_id"]) != Some(run)
                {
                    return None;
                }
                view.study.run_error = None;
                view.study.linked = None;
                view.tab = Tab::Network;
                if view.scope == Scope::Solver && matching_run(&view.study.report, &view.detail, run)
                {
                    view.read_list(project, 0, Value::Null);
                }
                else
                {
                    view.open_scope(project, Scope::Solver);
                }
                view.select(project, json!({"kind":"solver","artifact_id":run}));
                if !matching_run(&view.study.report, &view.detail, run)
                {
                    view.tab = Tab::Studies;
                    view.study.run_error = Some(view.error.take().unwrap_or_else(||
                        "실행의 원본과 보고서 입력 개정이 일치하지 않습니다. 연구를 다시 선택하세요.".to_owned()));
                    return Some(view.study.runs[index].handle());
                }
                view.study.linked = Some((study, run));
                Some(view.study.return_focus.handle())
            })))
        });
        div().flex().flex_wrap().gap_2().children(controls)
    }

    /// @brief 같은 실행에서만 복귀를 노출하고 재조회 뒤에도 선택한 연구 탭의 초점을 유지한다.
    pub(in crate::result_view) fn return_to_report(&self, source: &Value, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let (study, run) = self.linked?;
        if self.selected != Some(Selection::Native(study)) || source["kind"] != "solver"
            || identity(&source["artifact_id"]) != Some(run)
        {
            return None;
        }
        let button = control("study-return-report", "수렴 연구 보고서로 돌아가기", 40);
        Some(self.return_focus.track(command(button, cx, move |view, project|
        {
            if view.study.linked != Some((study, run)) || !matching_run(&view.study.report, &view.detail, run)
            {
                return None;
            }
            view.tab = Tab::Studies;
            view.study.list(project);
            Some(view.study.tab_focus.clone())
        })))
    }
}
