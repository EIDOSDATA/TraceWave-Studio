//! @brief 작업표와 이벤트에서 같은 접수 기록으로 고정 참조를 식별한다.

use super::{Job, Operation, Project, Uuid, Value, json, result, uuid};
use crate::solver::NATIVE_REFERENCE_PROFILE;
use std::collections::{BTreeMap, BTreeSet};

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
pub(in crate::project) struct Registrations
{
    owners: BTreeMap<Uuid, Option<Uuid>>,
    plans: Links,
    preparations: Links,
}

impl Registrations
{
    /// @brief 개정 번호나 접수 시각이 같은 작업도 원래 계획 ID와 준비 ID로 연결한다.
    pub(in crate::project) fn read(project: &Project) -> Self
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
        let mut invalid_ids = BTreeSet::new();
        for (key, job) in &project.state.jobs
        {
            if let Operation::SolverPlan { plan } = &job.operation
                && plan["analysis_profile"] == NATIVE_REFERENCE_PROFILE
            {
                let Some(id) = uuid(&plan["plan_id"]) else
                {
                    if let Some(raw) = plan["plan_id"].as_str()
                    {
                        invalid_ids.insert(raw);
                    }
                    continue;
                };
                let source = Origin::plan(plan, owners.get(key).copied().flatten())
                    .filter(|_| owners.get(key) != Some(&None));
                plans.entry(id).and_modify(|old| *old = None).or_insert(source);
            }
        }
        let mut preparations = Links::new();
        for (key, job) in &project.state.jobs
        {
            if let Operation::SolverPrepare { analysis_plan, prepared_id, .. } = &job.operation
            {
                let id = &analysis_plan["plan_id"];
                let source = match lookup(&plans, id)
                {
                    Some(source) => source,
                    None if id.as_str().is_some_and(|raw| invalid_ids.contains(raw)) => None,
                    None if owners.contains_key(key) => None,
                    None => continue,
                };
                let owner = owners.get(key);
                let source = source.filter(|source| owner != Some(&None) && owner.copied().flatten() == source.campaign);
                preparations.entry(*prepared_id).and_modify(|old| *old = None).or_insert(source);
            }
        }
        Self { owners, plans, preparations }
    }

    /// @brief 일반 해석 이력에서는 단독 참조와 출처가 불완전한 고정 참조도 제외한다.
    pub(in crate::project) fn is_reference(&self, key: &Uuid, job: &Job) -> bool
    {
        self.origin(key, job).is_some()
    }

    /// @brief 작업표와 이벤트에 같은 입력 개정을 연결하고 일반 작업의 참조 필드는 생략한다.
    pub(super) fn describe(&self, project: &Project, key: &Uuid, job: &Job) -> (Option<Uuid>, Option<Value>)
    {
        let Some((origin, phase)) = self.origin(key, job) else
        {
            return (project.desktop_input_revision(job), None);
        };
        let Some(origin) = origin else
        {
            return (project.desktop_input_revision(job), Some(json!({"kind":"unknown","phase":phase})));
        };
        let kind = if origin.campaign.is_some()
        {
            "campaign"
        }
        else
        {
            "standalone"
        };
        let reference = json!({"kind":kind, "grid_mm":origin.grid_mm, "phase":phase,
            "campaign":origin.campaign, "revision":origin.revision});
        (Some(origin.revision), Some(reference))
    }

    /// @brief 접수 정보만 확인하며 출처가 불완전하면 단계만 전달한다.
    fn origin(&self, key: &Uuid, job: &Job) -> Option<(Option<Origin>, &'static str)>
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
            return Some((Some(origin), phase));
        }
        if source.is_some() || owner.is_some() || result(job)["profile"] == NATIVE_REFERENCE_PROFILE
            || matches!(&job.operation, Operation::SolverPlan { plan } if plan["analysis_profile"] == NATIVE_REFERENCE_PROFILE)
        {
            return Some((None, phase));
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
