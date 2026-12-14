//! @brief 격자 연구의 원래 사양·스냅샷·후보 계획을 소유 프로젝트에 등록한다.

mod specification;
mod execution;
mod assessment;
mod peak;
mod radiation;
mod adaptive;
mod desktop;

#[cfg(test)]
mod recorded;
#[cfg(test)]
mod historical;

pub use desktop::{DesktopStudyAction, DesktopStudyInput, DesktopStudyPlan};

use super::*;
use crate::solver::{make_native_plan, solver_digest, verify_transform};
use specification::{Specification, initial_specification};
pub(super) use specification::{linear_samples, native_pcb_settings};
pub(crate) use execution::StudyControl;
pub(super) use execution::StudyStatus;

const MAX_STUDIES: usize = 32;
const DEFINITION: &str = "rfad.project-study-definition/0.1";
const VIEW: &str = "rfad.project-study-view/0.1";

/// @brief 단일 격자 연구와 명시 스윕에 같은 초기 수치 설정을 제공한다.
pub(super) fn initial_solver_settings() -> Value
{
    json!({"frequency_hz":{"start":2.4e9,"stop":2.4835e9,"count":201},"grid_mm":0.4,"air_padding_mm":90,
        "curve_tolerance_mm":0.025,"max_timesteps":100_000,"end_criterion":1e-5,
        "mesh_policy":{"kind":"graded_air","air_cell_mm":6,"growth_ratio":1.5}})
}

pub(crate) struct StudyCreate<'a>
{
    pub epoch: Uuid,
    pub key: &'a str,
    pub digest: String,
    pub expected: Uuid,
    pub specification: &'a Value,
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Study
{
    pub(super) id: Uuid,
    pub(super) name: String,
    pub snapshot: Value,
    specification: Value,
    runtime_identity: Value,
    definition: Value,
    cases: Vec<StudyCase>,
    pub(super) created_at: i64,
    #[serde(default)]
    pub(super) state: StudyStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    current_job: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) assessment: Option<Value>,
}

#[derive(Clone, Deserialize, Serialize)]
struct StudyCase
{
    grid_mm: f64,
    analysis_plan: Value,
    estimated_memory_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prepared_plan: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    result_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    attempts: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refinement: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sample_evidence: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    field_decision: Option<Value>,
}

struct StudyPlans
{
    spec: Specification,
    source: Value,
    snapshot: Value,
    plans: Vec<Value>,
    runtime: Value,
    guards: Vec<Value>,
}

impl StudyPlans
{
    fn build(spec: Specification, source: Value, snapshot: Value, executable: &Path, timeout: Option<f64>) -> Result<Self>
    {
        let plans = spec.native_inputs()?.into_iter().map(|settings| {
            let mut plan = make_native_plan(snapshot.clone(), source.clone(), settings, executable)?;
            if let Some(seconds) = timeout
            {
                let limit = plan["resource_estimate"]["max_wall_time_seconds"].as_f64()
                    .ok_or(Error::Integrity("연구 후보의 실행 시간 한도를 읽을 수 없습니다."))?;
                if !seconds.is_finite() || seconds <= 0.0 || seconds > limit
                {
                    return Err(Error::Resource("후보별 시간 한도는 네이티브 실행 예산 이내여야 합니다."));
                }
                plan["resource_estimate"]["max_wall_time_seconds"] = json!(seconds);
            }
            Ok(plan)
        }).collect::<Result<Vec<_>>>()?;
        let runtime = plans[0]["runtime_identity"].clone();
        let guards = verify_plans(&plans, &runtime, &snapshot)?;
        Ok(Self { spec, source, snapshot, plans, runtime, guards })
    }
}

impl Project
{
    /// @brief 현재 개정과 사용자가 수정할 수치 초기값을 읽는다.
    pub(crate) fn study_context(&self, runtime_configured: bool) -> Result<Value>
    {
        let source = self.read_revision(self.head())?;
        let mut specification = initial_specification();
        let mut port_band = Value::Null;
        if let Some([port]) = source["ports"].as_array().map(Vec::as_slice)
            && let (Some(lower),Some(upper)) = (frequency(&source,&port["validity_hz"]["min"]),frequency(&source,&port["validity_hz"]["max"]))
        {
            let start = lower.max(1e6);
            let stop = upper.min(50e9).min(2. * start);
            if start < stop
            {
                specification["settings"]["frequency_hz"] = json!({"start":start,"stop":stop,"count":201});
                port_band = json!({"min":lower,"max":upper});
            }
        }
        Ok(json!({"project_id":self.id(),"revision_id":self.head(),"runtime_configured":runtime_configured,
            "port_band_hz":port_band,"initial_specification":specification,"material_defaults_supplied":false}))
    }

    /// @brief 현재 설계를 수정하지 않고 사양·후보를 검수한 다음 원래 개정과 함께 고정한다.
    pub(crate) fn create_study(&mut self, request: StudyCreate<'_>, executable: Option<&Path>, now: i64) -> Result<Value>
    {
        let (key, cached) = self.check_study_create(&request, now)?;
        if let Some(response) = cached
        {
            return Ok(response);
        }
        let executable = executable.ok_or(Error::Unsupported("연구 생성에는 구성한 네이티브 openEMS가 필요합니다."))?;
        let spec = Specification::parse(request.specification)?;
        let source = self.read_revision(request.expected)?;
        let snapshot = self.study_snapshot(request.expected, &source, &spec, now)?;
        let plans = StudyPlans::build(spec, source, snapshot, executable, None)?;
        self.publish_study(request, key, plans, None, now)
    }

    fn check_study_create(&self, request: &StudyCreate<'_>, now: i64) -> Result<(Uuid, Option<Value>)>
    {
        let key = external_key(request.epoch,request.key)?;
        if let Some(record) = self.state.study_receipts.get(&key)
        {
            check_cached_request(record.expires_at,&record.digest,&request.digest,now)?;
            return Ok((key, Some(record.response.clone())));
        }
        self.reject_other_response_key(key,&request.digest,now)?;
        if self.state.receipts.contains_key(&key) || self.state.jobs.contains_key(&key)
        {
            return Err(Error::Conflict("같은 요청 키를 다른 명령에 사용할 수 없습니다."));
        }
        self.check_epoch(request.epoch,now)?;
        if self.state.studies.len() >= MAX_STUDIES || self.receipt_count() >= MAX_RECEIPTS
        {
            return Err(Error::Resource("연구 또는 영수증의 보존 상한을 초과했습니다."));
        }
        if self.head() != request.expected
        {
            return Err(Error::Conflict("연구를 작성한 프로젝트 개정이 바뀌었습니다."));
        }
        Ok((key, None))
    }

    fn study_snapshot(&self, revision: Uuid, source: &Value, spec: &Specification, now: i64) -> Result<Value>
    {
        if source["ports"].as_array().is_none_or(|ports| ports.len() != 1)
        {
            return Err(Error::Unsupported("이 격자 연구는 한 개의 저장 집중 포트를 사용합니다."));
        }
        self.snapshot_reference(revision, source, Uuid::new_v4(), &format!("일반 프로젝트 연구: {}", spec.name), now)
    }

    fn publish_study(&mut self, request: StudyCreate<'_>, key: Uuid, verified: StudyPlans, origin: Option<&Value>, now: i64)
        -> Result<Value>
    {
        let StudyPlans { spec, source, snapshot, plans, runtime, guards } = verified;
        let id = Uuid::new_v4();
        let folder = self.solver_folder(id)?;
        let mut cases = Vec::with_capacity(plans.len());
        for (index, (plan,&grid)) in plans.iter().zip(&spec.grid_levels_mm).enumerate()
        {
            let artifact = self.seal_solver_file(&folder,&format!("plan-{index}.json"),&canonical_bytes(plan)?)?;
            let analysis_plan = json!({"plan_id":plan["plan_id"],"content_hash":canonical_hash(plan)?,"artifact":artifact});
            cases.push(StudyCase {grid_mm:grid,analysis_plan,estimated_memory_bytes:estimated_memory(plan)?,
                prepared_plan:None,result_id:None,attempts:Vec::new(),refinement:None,sample_evidence:None,field_decision:None});
        }
        let mut definition = json!({"schema":DEFINITION,"study_id":id,"snapshot":snapshot,"specification":request.specification,
            "preflight_guards":guards,"plans":cases.iter().map(|case| &case.analysis_plan).collect::<Vec<_>>(),"runtime_identity":runtime});
        if let Some(origin) = origin
        {
            definition["desktop_input"] = origin.clone();
        }
        let definition = self.seal_solver_file(&folder,"definition.json",&canonical_bytes(&definition)?)?;
        self.seal_snapshot(&snapshot,&source)?;
        let entry = Study {id,name:spec.name,snapshot:snapshot.clone(),specification:request.specification.clone(),
            runtime_identity:runtime,definition,cases,created_at:now,state:StudyStatus::Ready,current_job:None,message:None,assessment:None};
        let response = json!({"study_id":id,"state":"ready","snapshot":snapshot});
        let mut state = self.state.clone();
        state.studies.insert(id,entry);
        state.study_receipts.insert(key,ResponseReceipt {digest:request.digest,expires_at:now + RETENTION_SECONDS,response:response.clone()});
        self.publish_state(state)?;
        Ok(response)
    }

    /// @brief 소유 프로젝트의 연구 등록 목록을 최근 생성 순서로 반환한다.
    pub fn study_list(&self) -> Value
    {
        let mut studies: Vec<_> = self.state.studies.values().collect();
        studies.sort_by_key(|study| std::cmp::Reverse((study.created_at,study.id)));
        json!({"studies":studies.iter().map(|study| json!({"study_id":study.id,"name":study.name,
            "state":study.state,"created_at":study.created_at})).collect::<Vec<_>>()})
    }

    /// @brief 엔진을 실행하지 않고 봉인된 정의·원본·후보를 검증하여 상태를 반환한다.
    pub(crate) fn study_get(&self, id: Uuid, executable: Option<&Path>) -> Result<Value>
    {
        self.study_view(id, executable, false)
    }

    /// @brief 보고서에 게시된 당시 판정과 파일 참조를 그대로 반환한다.
    pub fn saved_study_report(&self, id: Uuid) -> Result<Value>
    {
        self.study_view(id, None, true)
    }

    fn study_view(&self, id: Uuid, executable: Option<&Path>, saved_only: bool) -> Result<Value>
    {
        let study = self.state.studies.get(&id).ok_or(Error::Schema("현재 프로젝트의 연구를 찾을 수 없습니다."))?;
        self.verify_study_definition(study)?;
        let mut rows = Vec::with_capacity(study.cases.len());
        for (index,case) in study.cases.iter().enumerate()
        {
            let plan = self.verify_study_case(study,case)?;
            let phase = if case.result_id.is_some() {"done"} else if case.prepared_plan.is_some() {"solve"} else {"prepare"};
            let mut row = json!({"index":index,"grid_mm":case.grid_mm,"phase":phase,"attempt_count":case.attempts.len(),
                "result_id":case.result_id,"power_balance":null,"estimated_memory_bytes":case.estimated_memory_bytes});
            if case.result_id.is_some()
            {
                let lines: [usize; 3] = serde_json::from_value(plan["resource_estimate"]["grid_line_counts"].clone())?;
                row["native_grid_points"] = json!(lines.into_iter().product::<usize>());
            }
            for (key,value) in [("refinement",&case.refinement),("sample_evidence",&case.sample_evidence),
                ("field_decision",&case.field_decision)]
            {
                if let Some(value) = value
                {
                    row[key] = value.clone();
                }
            }
            rows.push(row);
        }
        let current = study.current_job.and_then(|key| self.state.jobs.get(&key))
            .map(|job| json!({"job_id":job.id,"state":job.state(),"run_id":job.run_id}));
        let matches = executable.is_some_and(|path| {
            solver_digest(path).is_ok_and(|hash| study.runtime_identity["engine_sha256"] == hash)
                && verify_transform(path,&study.runtime_identity).is_ok()
        });
        let assessment = if saved_only
        {
            self.read_study_assessment(study)?.unwrap_or(Value::Null)
        }
        else
        {
            self.study_assessment(study)?
        };
        let mut result = json!({"schema":VIEW,"study_id":id,"project_id":self.id(),"name":study.name,"state":study.state,
            "snapshot":study.snapshot,"specification":study.specification,"created_at":study.created_at,
            "source_revision_matches_current":study.snapshot["revision_id"] == json!(self.head()),
            "cases":rows,"current_job":current,"message":study.message.as_deref().unwrap_or("스냅샷과 모든 계획을 고정했습니다."),
            "assessment":assessment,"runtime_configured":executable.is_some(),"runtime_matches":matches,"power_unit":"W*s^2",
            "absolute_power_w":null,"physics_validated":false,"fabrication_validated":false,"measurement_validated":false});
        if saved_only
        {
            result["assessment_artifact"] = json!(study.assessment);
        }
        if canonical_bytes(&result)?.len() > 60 * 1024
        {
            return Err(Error::Resource("연구 표시 자료가 60 KiB를 초과했습니다."));
        }
        Ok(result)
    }

    fn verify_study_definition(&self, study: &Study) -> Result<Value>
    {
        let raw = self.read_artifact_reference(&study.definition,256 * 1024)?;
        let definition: Value = serde_json::from_slice(&raw)?;
        let cases_match = if study.specification["field_adaptive"].is_object()
        {
            definition["schema"] == adaptive::DEFINITION && study.cases.first().is_some_and(|first| definition["initial_plan"] == first.analysis_plan)
        }
        else
        {
            definition["schema"] == DEFINITION
                && definition["plans"] == json!(study.cases.iter().map(|case| &case.analysis_plan).collect::<Vec<_>>())
        };
        if canonical_bytes(&definition)? != raw || !cases_match || definition["study_id"] != json!(study.id)
            || definition["snapshot"] != study.snapshot || definition["specification"] != study.specification
            || definition["specification"]["name"].as_str() != Some(study.name.as_str())
            || definition["runtime_identity"] != study.runtime_identity
        {
            return Err(Error::Integrity("연구의 불변 정의 또는 사례 참조가 등록 내용과 다릅니다."));
        }
        let source = self.frozen_source(&study.snapshot)?;
        if let Some(origin) = definition.get("desktop_input")
        {
            let id = crate::physical_setup::identity(&origin["condition_id"])?;
            let record = desktop::saved_condition(&source, id)?;
            if origin["condition_sha256"] != canonical_hash(record)?
            {
                return Err(Error::Integrity("봉인한 연구의 저장 조건 출처가 다릅니다."));
            }
        }
        Ok(definition)
    }

    /// @brief 계획만 필요한 호출도 완료 사례의 원본 지문을 같은 방법으로 확인한다.
    fn verify_study_case(&self, study: &Study, case: &StudyCase) -> Result<Value>
    {
        self.verified_study_case_data(study, case).map(|(plan, _)| plan)
    }

    /// @brief 원문 조회 시 계획 대조를 통과한 같은 복소 자료를 다시 읽지 않고 사용한다.
    fn verified_study_case_data(&self, study: &Study, case: &StudyCase) -> Result<(Value, Option<Value>)>
    {
        let plan = self.read_solver_artifact(&case.analysis_plan)?;
        if plan["snapshot"] != study.snapshot || plan["runtime_identity"] != study.runtime_identity
            || plan["case"]["settings"]["auto_mesh"]["grid_mm"] != case.grid_mm || estimated_memory(&plan)? != case.estimated_memory_bytes
        {
            return Err(Error::Integrity("연구의 봉인한 사례 계획과 기준 개정 또는 격자가 다릅니다."));
        }
        if let Some(lineage) = &case.refinement
        {
            self.verify_field_lineage(lineage,&plan)?;
        }
        if let Some(reference) = &case.prepared_plan
        {
            let prepared = self.read_solver_artifact(reference)?;
            if prepared["analysis_plan"] != case.analysis_plan || prepared["snapshot"] != study.snapshot
                || prepared["runtime_identity"] != study.runtime_identity
            {
                return Err(Error::Integrity("연구 준비가 봉인한 분석 계획에 속하지 않습니다."));
            }
        }
        if let Some(id) = case.result_id
        {
            let job = self.completed_solver_job(id)?;
            let event = job.events.last().ok_or(Error::Integrity("완료한 연구 사례의 게시 증거가 없습니다."))?;
            let result = self.verified_solver_dataset(job,&event["operation_result"])?;
            if result["provenance"]["analysis_plan_id"] != case.analysis_plan["plan_id"]
                || result["provenance"]["prepared_plan_id"] != case.prepared_plan.as_ref().map_or(Value::Null, |plan| plan["prepared_plan_id"].clone())
                || result["provenance"]["source_hash"] != study.snapshot["content_hash"]
            {
                return Err(Error::Integrity("연구 후보의 완료 결과가 원래 준비와 저장 개정에 속하지 않습니다."));
            }
            return Ok((plan, Some(result)));
        }
        Ok((plan, None))
    }
}

fn verify_plans(plans: &[Value], runtime: &Value, snapshot: &Value) -> Result<Vec<Value>>
{
    let domain = |plan: &Value| -> Result<Value> {
        let mesh: [Vec<f64>; 3] = serde_json::from_value(plan["case"]["native"]["mesh_mm"].clone())?;
        let extents = mesh.each_ref().map(|axis| [axis.first().copied(),axis.last().copied()]);
        Ok(json!([extents,plan["case"]["projection"]["boundary_conditions"]["pml_inner_boundary_mm"]]))
    };
    let first = domain(&plans[0])?;
    let radiation = &plans[0]["case"]["projection"]["radiation_recording"];
    for plan in plans
    {
        if plan["runtime_identity"] != *runtime || plan["snapshot"] != *snapshot
        {
            return Err(Error::Integrity("연구 후보의 스냅샷 또는 해석 프로그램이 일치하지 않습니다."));
        }
        if domain(plan)? != first
        {
            return Err(Error::Geometry("격자 연구는 외곽과 PML 시작면을 고정해야 합니다."));
        }
        let next = &plan["case"]["projection"]["radiation_recording"];
        if ["start_mm","stop_mm","center_m","radius_m","frequency_hz","theta_deg","phi_deg","surrounding_medium","field_recording"]
            .iter().any(|key| next[*key] != radiation[*key])
        {
            return Err(Error::Geometry("격자 연구는 원거리장 기록 면과 표본의 실제 좌표를 고정해야 합니다."));
        }
    }
    if radiation.is_null()
    {
        return Ok(vec![json!({"fixed_outer_domain_and_pml_interfaces":true});plans.len() - 1]);
    }
    plans.windows(2).map(|pair| {
        let mesh = |plan: &Value| serde_json::from_value::<[Vec<f64>; 3]>(plan["case"]["native"]["mesh_mm"].clone());
        let left = mesh(&pair[0])?;
        let right = mesh(&pair[1])?;
        let points = |lines: &[Vec<f64>; 3]| lines.iter().map(Vec::len).product::<usize>();
        let widths = |lines: &[f64]| {
            let open = lines.windows(2).take(8).map(|pair| pair[1]-pair[0]);
            open.chain(lines.windows(2).skip(lines.len()-9).map(|pair| pair[1]-pair[0])).collect::<Vec<_>>()
        };
        if points(&left) >= points(&right) || left.iter().zip(right).any(|(a,b)| widths(a) != widths(&b))
        {
            return Err(Error::Geometry("방사 격자 연구는 PML 폭을 고정하고 실제 전체 격자점을 늘려야 합니다."));
        }
        Ok(json!({"same_snapshot_source_runtime":true,"same_phase_center_radius_frequencies":true,
            "fixed_outer_domain_and_pml_interfaces":true,"fixed_pml_cell_widths":true,"recording_planes_fixed":true,
            "angles_fixed":true,"grid_setting_refines":true,"actual_grid_points_increase":true,"passed":true}))
    }).collect()
}

pub(super) fn estimated_memory(plan: &Value) -> Result<u64>
{
    let lines: [u64; 3] = serde_json::from_value(plan["resource_estimate"]["grid_line_counts"].clone())?;
    Ok(128 * 1024 * 1024 + lines.into_iter().product::<u64>() * 160)
}

fn frequency(source: &Value, value: &Value) -> Option<f64>
{
    let quantity = value["parameter_id"].as_str().map_or(value, |id| &source["parameters"][id]["quantity"]);
    (quantity["dimension"] == "frequency").then(|| quantity["value_si"].as_f64()).flatten()
        .filter(|number| number.is_finite() && *number > 0.)
}
