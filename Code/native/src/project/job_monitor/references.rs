//! @brief 작업표와 하단 도크의 짧은 설명은 접수된 계획에서 읽고 파일 대조는 선택 시 수행한다.

use super::{Job, Operation, Project, Uuid, Value, json, result, uuid};
use crate::solver::NATIVE_REFERENCE_PROFILE;
use std::collections::BTreeMap;

/// @brief 고정 참조의 준비와 실행은 처음 접수된 계획과 같은 격자 및 캠페인에 속한다.
#[derive(Clone, Copy)]
struct Origin
{
    campaign: Option<Uuid>,
    revision: Uuid,
    grid_mm: f64,
}

/// @brief 중복 ID와 누락된 계획은 일반 기판 해석이나 다른 검증 격자로 추정하지 않는다.
type Links = BTreeMap<Uuid, Option<Origin>>;

/// @brief 한 번의 목록 조회에서 같은 계획과 준비를 다시 검색하지 않는다.
pub(super) struct Registrations
{
    owners: BTreeMap<Uuid, Option<Uuid>>,
    plans: Links,
    preparations: Links,
}

impl Registrations
{
    /// @brief 개정 번호나 접수 시각이 같은 작업도 원래 계획 ID와 준비 ID로 연결한다.
    pub(super) fn read(project: &Project) -> Self
    {
        let mut owners = BTreeMap::new();
        for (id, entry) in &project.state.rf_validations
        {
            for key in entry.job_keys()
            {
                let owner = (*id == entry.id).then_some(*id);
                owners.entry(key).and_modify(|old| *old = None).or_insert(owner);
            }
        }
        let mut plans = Links::new();
        for (key, job) in &project.state.jobs
        {
            if let Operation::SolverPlan { plan } = &job.operation
                && plan["analysis_profile"] == NATIVE_REFERENCE_PROFILE
                && let Some(id) = uuid(&plan["plan_id"])
            {
                let source = Origin::plan(plan, owners.get(key).copied().unwrap_or(None));
                plans.entry(id).and_modify(|old| *old = None).or_insert(source);
            }
        }
        let mut preparations = Links::new();
        for (key, job) in &project.state.jobs
        {
            if let Operation::SolverPrepare { analysis_plan, prepared_id, .. } = &job.operation
                && let Some(source) = lookup(&plans, &analysis_plan["plan_id"])
            {
                let source = source.filter(|source| owners.get(key).copied().unwrap_or(None) == source.campaign);
                preparations.entry(*prepared_id).and_modify(|old| *old = None).or_insert(source);
            }
        }
        Self { owners, plans, preparations }
    }

    /// @brief 선택 전에는 상태 파일의 접수 정보만 전달한다. 봉인 파일을 읽거나 판정 결과를 만들지 않는다.
    pub(super) fn describe(&self, key: &Uuid, job: &Job) -> Option<Value>
    {
        let (source, phase) = match &job.operation
        {
            Operation::SolverPlan { plan } => (lookup(&self.plans, &plan["plan_id"]), "plan"),
            Operation::SolverPrepare { prepared_id, .. } => (self.preparations.get(prepared_id).copied(), "prepare"),
            Operation::SolverRun { prepared_plan, raw_result_id, .. } =>
            {
                let phase = if raw_result_id.is_some()
                {
                    "postprocess"
                }
                else
                {
                    "solve"
                };
                (lookup(&self.preparations, &prepared_plan["prepared_plan_id"]), phase)
            }
            _ => return None,
        };
        let owner = self.owners.get(key);
        if let Some(Some(origin)) = source
            && owner != Some(&None) && origin.campaign == owner.copied().flatten()
            && super::input_revision(job).is_none_or(|revision| revision == origin.revision)
        {
            let kind = if origin.campaign.is_some()
            {
                "campaign"
            }
            else
            {
                "standalone"
            };
            return Some(json!({"kind":kind, "grid_mm":origin.grid_mm, "phase":phase,
                "campaign":origin.campaign, "revision":origin.revision}));
        }
        if source.is_some() || owner.is_some() || result(job)["profile"] == NATIVE_REFERENCE_PROFILE
            || matches!(&job.operation, Operation::SolverPlan { plan } if plan["analysis_profile"] == NATIVE_REFERENCE_PROFILE)
        {
            return Some(json!({"kind":"unknown","phase":phase}));
        }
        None
    }
}

impl Origin
{
    /// @brief 화면상 격자는 처음 등록한 유한한 양수만 표시한다.
    fn plan(plan: &Value, campaign: Option<Uuid>) -> Option<Self>
    {
        Some(Self
        {
            campaign,
            revision: uuid(&plan["snapshot"]["revision_id"])?,
            grid_mm: plan["case"]["mesh"]["interior_grid_mm"].as_f64()
                .filter(|grid| grid.is_finite() && *grid > 0.0)?,
        })
    }
}

/// @brief 참조에 없는 ID와 고유하지 않은 ID를 구분한다.
fn lookup(links: &Links, value: &Value) -> Option<Option<Origin>>
{
    links.get(&uuid(value)?).copied()
}
