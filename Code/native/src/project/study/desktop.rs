//! @brief 데스크톱의 격자 연구 입력을 읽고 검사 후 같은 개정에 계획을 봉인한다.

use super::{Project, StudyControl, StudyCreate, StudyPlans, Specification, estimated_memory, initial_specification,
    solver_digest, verify_transform};
use crate::{Error, Result, canonical_hash, native_openems, solver::MAX_RUN_SECONDS};
use serde_json::{Value, json};
use std::path::PathBuf;
use time::OffsetDateTime;
use uuid::Uuid;

struct InputOwner
{
    project: Uuid,
    root: PathBuf,
    revision: Uuid,
    command: Uuid,
    specification: Value,
    reference: Value,
}

/// @brief 본창이 사용자 입력으로 접수할 수 있는 연구 제어이다.
#[derive(Clone, Copy)]
pub enum DesktopStudyAction
{
    Start,
    Cancel,
    Resume,
}

impl DesktopStudyAction
{
    fn method(self) -> &'static str
    {
        match self
        {
            Self::Start => "study.start",
            Self::Cancel => "study.cancel",
            Self::Resume => "study.resume",
        }
    }
}

pub struct DesktopStudyInput
{
    owner: InputOwner,
    spec: Specification,
    source: Value,
    snapshot: Value,
    executable: PathBuf,
    timeout: f64,
}

pub struct DesktopStudyPlan
{
    owner: InputOwner,
    plans: StudyPlans,
    report: Value,
}

pub(super) fn saved_condition(document: &Value, id: Uuid) -> Result<&Value>
{
    crate::project::solver_conditions::records(document).iter().find(|record| record["id"] == json!(id))
        .ok_or(Error::MissingArtifact("연구의 기준 저장 해석 조건이 없습니다."))
}

impl DesktopStudyInput
{
    /// @brief 쓰기 권한 없이 모든 후보를 계산하고 동일 외곽, PML 시작면과 실행 환경을 대조한다.
    pub fn compute(self) -> Result<DesktopStudyPlan>
    {
        let Self { owner, spec, source, snapshot, executable, timeout } = self;
        let plans = StudyPlans::build(spec, source, snapshot, &executable, Some(timeout))?;
        let cases = plans.plans.iter().zip(&plans.spec.grid_levels_mm).map(|(plan, grid)| {
            let resource = &plan["resource_estimate"];
            let lines: [u64; 3] = serde_json::from_value(resource["grid_line_counts"].clone())?;
            Ok(json!({"grid_mm":grid,"grid_points":lines.into_iter().product::<u64>(),
                "cells":resource["cells"],"memory_bytes":estimated_memory(plan)?}))
        }).collect::<Result<Vec<_>>>()?;
        let report = json!({"revision_id":owner.revision,"cases":cases,"case_timeout_seconds":timeout,
            "first_pass_timeout_seconds":timeout * cases.len() as f64,"preflight_guards":plans.guards,
            "radiation":plans.plans[0]["case"]["projection"]["radiation_recording"]});
        Ok(DesktopStudyPlan { owner, plans, report })
    }
}

impl DesktopStudyPlan
{
    /// @brief 저장 전에 계산 후보와 한도를 읽는다.
    pub fn report(&self) -> &Value
    {
        &self.report
    }
}

impl Project
{
    /// @brief 다른 화면에서도 진행할 수 있도록 현재 연구의 식별자를 읽는다.
    pub fn desktop_active_grid_study(&self) -> Option<Uuid>
    {
        self.state.studies.values().find(|study| study.state.active()).map(|study| study.id)
    }

    /// @brief 공개 연구의 동일한 영수증과 네이티브 슬롯을 사용해 제어 요청을 접수한다.
    pub fn control_desktop_study(&mut self, study: Uuid, action: DesktopStudyAction, command: Uuid) -> Result<Value>
    {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let epoch = self.issue_epoch(now)?.id;
        let key = format!("gpui-grid-study-control-{command}");
        let method = action.method();
        let digest = canonical_hash(&json!({"method":method,"context":{"project_id":self.id()},"input":{"study_id":study}}))?;
        let executable = native_openems();
        self.control_study(StudyControl {method,id:study,epoch,key:&key,digest}, executable.as_deref(), false, now)
    }

    /// @brief 해당 연구가 소유한 준비 작업과 openEMS의 영속 상태만 한 차례 진행한다.
    pub fn tick_desktop_study(&mut self, id: Uuid) -> Result<()>
    {
        if self.desktop_active_grid_study() != Some(id)
        {
            return Ok(());
        }
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let executable = native_openems();
        let job = self.state.studies.get(&id).and_then(|study| study.current_job)
            .and_then(|key| self.state.jobs.get(&key)).map(|job| job.id);
        if let Some(id) = job
        {
            self.run_pending_matching(now, |row| row.id == id)?;
            self.tick_solver(executable.as_deref(), now)?;
        }
        self.tick_study(executable.as_deref(), now)
    }

    /// @brief 현재 또는 최근 후보 시도의 작업 상태와 봉인 산출물 참조를 읽는다.
    pub fn desktop_study_progress(&self, id: Uuid) -> Result<Value>
    {
        let study = self.state.studies.get(&id).ok_or(Error::MissingArtifact("현재 프로젝트의 연구를 찾을 수 없습니다."))?;
        let cases = study.cases.iter().map(|case| {
            let job = case.attempts.last().and_then(|owner| self.state.jobs.get(owner));
            let preparing = job.filter(|job| matches!(job.operation, crate::project::Operation::SolverPrepare { .. }));
            let solving = job.filter(|job| matches!(job.operation, crate::project::Operation::SolverRun { .. }));
            let prepare = if case.prepared_plan.is_some()
            {
                "completed"
            }
            else
            {
                preparing.map_or("queued", |job| job.state())
            };
            let solve = if case.result_id.is_some()
            {
                "completed"
            }
            else
            {
                solving.map_or("queued", |job| job.state())
            };
            json!({"grid_mm":case.grid_mm,"prepare":prepare,"solve":solve,"result_id":case.result_id,
                "attempt_count":case.attempts.len(),"job_id":job.map(|job| job.id)})
        }).collect::<Vec<_>>();
        let current = study.current_job.and_then(|key| self.state.jobs.get(&key));
        Ok(json!({"study_id":id,"name":study.name,"state":study.state,"active":study.state.active(),"snapshot":study.snapshot,
            "message":study.message,"cases":cases,"current_job":current.map(|job| job.id),
            "current_events":current.map(|job| job.events.len()),"current_revision":self.saved_revision()}))
    }

    /// @brief 선택한 저장 조건의 원문에서 편집 초안을 시작한다.
    pub fn desktop_study_seed(&self, revision: Uuid, condition: Uuid) -> Result<Value>
    {
        if revision != self.saved_revision() || revision != self.head()
        {
            return Err(Error::Conflict("현재 설계를 저장한 뒤 연구 조건을 선택하십시오."));
        }
        let source = self.read_revision(revision)?;
        let record = saved_condition(&source, condition)?;
        let settings = &record["settings"];
        let mut specification = initial_specification();
        specification["settings"] = settings.clone();
        specification["grid_levels_mm"] = json!([settings["grid_mm"]]);
        Ok(json!({"revision_id":revision,"condition_id":condition,"condition_name":record["name"],
            "specification":specification,"case_timeout_seconds":MAX_RUN_SECONDS}))
    }

    /// @brief 같은 사본과 현재 저장 개정의 연구 사양을 읽기 전용 후보 계산으로 넘긴다.
    pub fn begin_desktop_study(&self, revision: Uuid, condition: Uuid, command: Uuid, specification: Value, timeout: f64)
        -> Result<DesktopStudyInput>
    {
        if revision != self.saved_revision() || revision != self.head()
        {
            return Err(Error::Conflict("현재 저장 개정으로 연구 계획을 다시 여십시오."));
        }
        if !timeout.is_finite() || timeout <= 0.0 || timeout > MAX_RUN_SECONDS as f64
        {
            return Err(Error::Resource("후보별 시간 한도는 네이티브 실행 예산 이내여야 합니다."));
        }
        let executable = native_openems().ok_or(Error::Unsupported("연구 생성에는 네이티브 openEMS가 필요합니다."))?;
        if specification["settings"].get("power_balance").is_some()
        {
            return Err(Error::Unsupported("현재 네이티브 격자 연구는 유전체와 도체의 독립 손실 적분을 지원하지 않습니다.")
                .at_field("settings.power_balance"));
        }
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let spec = Specification::parse(&specification)?;
        let source = self.read_revision(revision)?;
        let record = saved_condition(&source, condition)?;
        let reference = json!({"condition_id":condition,"condition_sha256":canonical_hash(record)?,"case_timeout_seconds":timeout});
        let snapshot = self.study_snapshot(revision, &source, &spec, now)?;
        let owner = InputOwner { project:self.id(), root:self.root.clone(), revision, command, specification, reference };
        Ok(DesktopStudyInput { owner, spec, source, snapshot, executable, timeout })
    }

    /// @brief 검토와 같은 계획을 게시하고 명시적인 연구 실행은 별도 요청으로 남긴다.
    pub fn publish_desktop_study(&mut self, pending: DesktopStudyPlan) -> Result<Value>
    {
        let DesktopStudyPlan { owner, plans, .. } = pending;
        if owner.project != self.id() || owner.root != self.root
        {
            return Err(Error::Conflict("연구를 검토한 프로젝트 사본이 다릅니다."));
        }
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let epoch = self.issue_epoch(now)?.id;
        let key = format!("gpui-grid-study-{}", owner.command);
        let digest = canonical_hash(&json!({"method":"study.create","context":{"project_id":self.id()},"input":{
            "expected_revision":owner.revision,"specification":owner.specification,"desktop_input":owner.reference}}))?;
        let request = StudyCreate { epoch, key:&key, digest, expected:owner.revision, specification:&owner.specification };
        let (key, cached) = self.check_study_create(&request, now)?;
        if let Some(cached) = cached
        {
            return Ok(cached);
        }
        if owner.revision != self.saved_revision()
        {
            return Err(Error::Conflict("연구를 검토한 개정이 현재 저장 개정과 다릅니다."));
        }
        let executable = native_openems().ok_or(Error::Unsupported("연구 생성에는 네이티브 openEMS가 필요합니다."))?;
        if plans.runtime["engine_sha256"] != solver_digest(&executable)?
        {
            return Err(Error::Version("연구를 검토한 네이티브 openEMS 실행 파일이 바뀌었습니다."));
        }
        verify_transform(&executable, &plans.runtime)?;
        self.publish_study(request, key, plans, Some(&owner.reference), now)
    }
}
