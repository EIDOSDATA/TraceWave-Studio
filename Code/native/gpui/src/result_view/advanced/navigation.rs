//! @brief 등록한 네트워크와 원래 해석의 관계를 다시 검증한 뒤 목록과 선택을 함께 전환한다.

use super::{AdvancedView, conditions};
use crate::result_view::{PAGE_SIZE, ResultView, Scope, Tab, array, workbench::{command, same_result}};
use crate::workspace::{Workspace, control};
use gpui::{Context, Div, div, prelude::*};
use serde_json::{Value, json};
use tracewave_core::Project;

/// @brief 등록 자료로 돌아올 때 원래의 조회 범위와 두 해시를 다시 대조한다.
#[derive(Clone)]
pub(super) struct ReturnSource
{
    scope: Scope,
    identity: Value,
}

impl AdvancedView
{
    /// @brief 등록 자료는 원래 실행으로, 그 실행은 출발했던 등록 자료로만 이동한다.
    pub(super) fn navigation(&self, report: &Value, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let (id, title) = if conditions::linked(report)
        {
            ("advanced-open-calculation", "원래 실행 열기")
        }
        else if self.back.is_some() && report["source"]["kind"] == "solver"
        {
            ("advanced-return-source", "등록 자료로 돌아가기")
        }
        else
        {
            return None;
        };
        let expected = identity(report);
        let generation = self.generation;
        let button = control(id, title, 47).track_focus(&self.transfer.focus);
        Some(div().flex().child(command(button, cx, move |view, project|
        {
            if view.tab != Tab::Advanced || !current_source(generation, view.advanced.generation, &expected, &view.detail)
            {
                return None;
            }
            if let Err(error) = view.follow_analysis_source(project)
            {
                // 등록 자료는 같아도 오류를 복구하는 새 단추로만 다시 요청할 수 있다.
                view.advanced.generation = uuid::Uuid::new_v4();
                view.advanced.error = Some(error);
            }
            if view.advanced.report.is_none()
            {
                return Some(view.advanced.entry_handle());
            }
            view.advanced.transfer.request();
            Some(view.advanced.transfer.focus.clone())
        })))
    }
}

/// @brief 같은 해시의 원본을 복원한 경우에도 실패한 열기 요청이 현재 명령을 대신하지 않는다.
pub(super) fn current_source(previous: uuid::Uuid, active: uuid::Uuid, expected: &Value, detail: &Value) -> bool
{
    previous == active && same_result(expected, detail)
}

impl ResultView
{
    /// @brief 유효한 대상 목록과 입력 스냅샷을 모두 확인한 후에만 현재 선택을 교체한다.
    fn follow_analysis_source(&mut self, project: &Project) -> Result<(), String>
    {
        let report = match conditions::read(project, &self.detail)
        {
            Ok(report) => report,
            Err(error) =>
            {
                self.advanced.reset();
                return Err(error);
            }
        };
        let (scope, source, back) = if conditions::linked(&report)
        {
            let back = ReturnSource { scope:self.scope, identity:identity(&report) };
            (Scope::Solver, json!({"kind":"solver","artifact_id":report["run_id"]}), Some(back))
        }
        else
        {
            let back = self.advanced.back.as_ref().ok_or("복귀할 등록 자료가 없습니다.")?;
            let source = &back.identity["source"];
            let scope = if back.scope == Scope::Current && source["revision_id"] != json!(project.head())
            {
                Scope::Archived
                {
                    revision: serde_json::from_value(source["revision_id"].clone()).map_err(|_| "조회 개정이 유효하지 않습니다.")?,
                    snapshot: serde_json::from_value(source["snapshot_id"].clone()).map_err(|_| "조회 스냅샷이 유효하지 않습니다.")?,
                }
            }
            else
            {
                back.scope
            };
            (scope, source.clone(), None)
        };
        let detail = project.describe_result(&source).map_err(conditions::source_error)?;
        if back.is_none() && !self.advanced.back.as_ref().is_some_and(|target| same_result(&target.identity, &detail))
        {
            return Err("등록 자료의 원래 고정값과 조회 결과가 다릅니다.".to_owned());
        }
        let target = conditions::read(project, &detail)?;
        if !same_calculation(&report, &target)
        {
            return Err("등록 자료와 실행의 입력 개정, 스냅샷 또는 포트 조건이 다릅니다.".to_owned());
        }
        let page = source_page(project, scope, &source)?;
        self.scope = scope;
        self.page = page;
        self.select(project, source);
        self.advanced.back = back;
        self.source_list.scroll.set_offset(Default::default());
        Ok(())
    }
}

/// @brief 이전 자료를 재확인할 최소한의 식별자만 유지한다.
fn identity(report: &Value) -> Value
{
    json!({"source":report["source"], "pin":report["pin"]})
}

/// @brief 두 원본은 각각의 봉인을 유지하되 같은 실행의 입력과 관측에 속해야 한다.
pub(super) fn same_calculation(first: &Value, second: &Value) -> bool
{
    let (registered, calculation) = if conditions::linked(first)
    {
        (first, second)
    }
    else
    {
        (second, first)
    };
    let shared = ["run_id", "input_revision", "input_snapshot", "port_ids", "reference_planes", "z0_ohm",
        "z0_frequency_dependent", "sample_count", "invalid_value_count", "parameter_kind"];
    conditions::linked(registered) && calculation["source_document_role"] == "calculation_snapshot"
        && calculation["source"]["kind"] == "solver" && calculation["source"]["artifact_id"] == registered["run_id"]
        && shared.iter().all(|key| registered[*key] == calculation[*key])
}

/// @brief 목록이 여러 쪽이어도 이동할 원본의 실제 행이 있는 쪽을 새로 조회한다.
fn source_page(project: &Project, scope: Scope, source: &Value) -> Result<Value, String>
{
    let mut query = match scope
    {
        Scope::Current => json!({"kind":"all"}),
        Scope::Solver => json!({"kind":"solver"}),
        Scope::Archived { revision, snapshot } => json!({"kind":"network","revision_id":revision,"snapshot_id":snapshot}),
        _ => return Err("현재 목록에서 원래 자료로 이동할 수 없습니다.".to_owned()),
    };
    query["limit"] = json!(PAGE_SIZE);
    query["offset"] = json!(0);
    loop
    {
        let page = project.result_sources(&query).map_err(conditions::source_error)?;
        if array(&page["items"]).iter().any(|row| row["has_dataset"] == true && row["source"] == *source)
        {
            return Ok(page);
        }
        let Some(next) = page["next_offset"].as_u64().filter(|next| *next > query["offset"].as_u64().unwrap_or_default()) else
        {
            return Err("선택한 원본을 현재 목록에서 찾을 수 없습니다.".to_owned());
        };
        query["catalog_hash"] = page["catalog_hash"].clone();
        query["offset"] = json!(next);
    }
}
