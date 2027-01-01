//! @brief 데스크톱의 격자 연구 입력을 읽고 검사 후 같은 개정에 계획을 봉인한다.

use super::{Project, StudyControl, StudyCreate, StudyPlans, Specification, estimated_memory, initial_specification,
    solver_digest, verify_transform};
use crate::{Error, Result, canonical_hash, native_openems, solver::MAX_RUN_SECONDS};
use serde_json::{Value, json};
use std::path::PathBuf;
use time::OffsetDateTime;
use uuid::Uuid;

mod progress;
mod recording;
mod setup;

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
    /// @brief 초안 교정과 실제 접수에서 같은 후보당 실행 상한을 사용한다.
    pub const MAX_CASE_TIMEOUT_SECONDS: u64 = MAX_RUN_SECONDS;

    /// @brief 시간 한도의 형식 교정과 별도로 유한한 양수와 실행 상한을 확인한다.
    pub fn validate_case_timeout(timeout: f64) -> Result<()>
    {
        if !timeout.is_finite() || timeout <= 0.0 || timeout > Self::MAX_CASE_TIMEOUT_SECONDS as f64
        {
            return Err(Error::Resource("후보별 시간 한도는 네이티브 실행 예산 이내여야 합니다."));
        }
        Ok(())
    }

    /// @brief 작업을 만들지 않고 접수와 같은 순서로 후보 시간 한도와 방사·손실 입력을 확인한다.
    pub fn validate_conditions(settings: &Value, timeout: f64) -> Result<()>
    {
        Self::validate_case_timeout(timeout)?;
        recording::validate(settings)
    }

    /// @brief 쓰기 권한 없이 모든 후보를 계산하고 동일 외곽, PML 시작면과 실행 환경을 대조한다.
    pub fn compute(self) -> Result<DesktopStudyPlan>
    {
        let Self { owner, spec, source, snapshot, executable, timeout } = self;
        let plans = StudyPlans::build(spec, source, snapshot, &executable, Some(timeout))?;
        let report = setup::report(&owner, &plans, timeout)?;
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
        DesktopStudyInput::validate_conditions(&specification["settings"], timeout)?;
        let executable = native_openems().ok_or(Error::Unsupported("연구 생성에는 네이티브 openEMS가 필요합니다."))?;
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
        let epoch = setup::publication_epoch(self, &owner, now)?;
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
