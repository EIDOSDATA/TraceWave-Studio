//! @brief 앞선 실제 전계에서 다음 격자를 선택하고 각각의 준비·해석·판정을 보존한다.

use super::{assessment::compare, *};
use crate::solver::{make_public_pcb_plan,native_runtime_identity};

mod desktop;
mod region;
#[cfg(test)]
mod tests;

pub(super) const DEFINITION: &str = "rfad.field-study-definition/0.1";
pub(super) const ASSESSMENT: &str = "rfad.field-study-assessment/0.1";

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Limits
{
    threshold_fraction: f64,
    max_rules: usize,
    memory_limit_mib: u64,
    max_rounds: usize,
    max_s11_complex_delta: f64,
}

impl Limits
{
    fn read(value: &Value) -> Result<Self>
    {
        let limits: Self = serde_json::from_value(value.clone())?;
        if !(1..=5).contains(&limits.max_rounds) || !(1..=16).contains(&limits.max_rules)
            || !(128..=16384).contains(&limits.memory_limit_mib)
            || [limits.threshold_fraction,limits.max_s11_complex_delta].into_iter().any(|value| !(value > 0. && value <= 2.))
        {
            return Err(Error::Schema("필드 연구의 반복, 규칙, 예상 메모리 또는 복소 변화 기준이 범위를 벗어났습니다."));
        }
        Ok(limits)
    }
}

/// @brief 새 전계 연구의 이름은 접수 경로와 무관하게 같은 길이와 공백 규칙으로 검사한다.
fn study_name(raw: Option<&str>) -> Result<&str>
{
    raw.map(str::trim).filter(|text| (1..=120).contains(&text.chars().count()))
        .ok_or(Error::Schema("연구 이름은 1~120자여야 합니다."))
}

impl Project
{
    /// @brief 현재 편집과 별개로 해당 계산 당시 설계, 전계 원문과 런타임을 한 연구에 고정한다.
    pub(crate) fn create_field_study(&mut self, request: StudyCreate<'_>, executable: Option<&Path>, now: i64) -> Result<Value>
    {
        let key = external_key(request.epoch, request.key)?;
        if let Some(response) = self.check_field_study_key(key, &request.digest, now)?
        {
            return Ok(response);
        }
        self.check_epoch(request.epoch, now)?;
        self.register_field_study(key, request.digest, request.expected, request.specification, executable, now)
    }

    /// @brief 같은 요청에 기존 응답을 돌려주고 다른 명령이 사용한 키의 중복 등록을 거절한다.
    fn check_field_study_key(&self, key: Uuid, digest: &str, now: i64) -> Result<Option<Value>>
    {
        if let Some(receipt) = self.state.study_receipts.get(&key)
        {
            check_cached_request(receipt.expires_at, &receipt.digest, digest, now)?;
            return Ok(Some(receipt.response.clone()));
        }
        self.reject_other_response_key(key, digest, now)?;
        if self.state.receipts.contains_key(&key) || self.state.jobs.contains_key(&key)
        {
            return Err(Error::Conflict("같은 요청 키를 다른 명령에 사용할 수 없습니다."));
        }
        Ok(None)
    }

    /// @brief 확인한 명령 키로 새 연구와 영수증을 한 번에 게시한다.
    fn register_field_study(
        &mut self, key: Uuid, digest: String, expected: Uuid, input: &Value, executable: Option<&Path>, now: i64,
    ) -> Result<Value>
    {
        if self.state.studies.len() >= MAX_STUDIES || self.receipt_count() >= MAX_RECEIPTS
        {
            return Err(Error::Resource("연구 또는 영수증의 보존 상한을 초과했습니다."));
        }
        if !exact(input,&["expected_revision","name","source","pin","selection","limits"])
            || !exact(&input["selection"],&["monitor_id","frequency_index","component","plane","roi"])
        {
            return Err(Error::Schema("필드 연구의 원래 자료, 선택 단면, 이름과 한계를 지정하십시오."));
        }
        let name = study_name(input["name"].as_str())?;
        let limits = Limits::read(&input["limits"])?;
        if self.head() != expected
        {
            return Err(Error::Conflict("연구를 여는 동안 현재 개정이 바뀌었습니다."));
        }
        let executable = executable.ok_or(Error::Unsupported("전계 반복 연구에 네이티브 openEMS가 필요합니다."))?;
        let source = &input["source"];
        let pin = &input["pin"];
        let resolved = self.pinned_source(source,pin)?;
        let run = resolved.producer(source)?.ok_or(Error::Unsupported("선택 자료에 연결한 PCB 해석 원문이 없습니다."))?;
        let (reference, original) = self.sealed_pcb_result(run)?;
        if super::super::solver_conditions::rows(&original["case"]["native"]["ports"]).len() != 1
        {
            return Err(Error::Unsupported("전계 반복 연구는 한 개의 봉인 전기장 급전을 사용합니다."));
        }
        let page = self.region_page(run,&input["selection"])?;
        let physical = region::anchor(&page)?;
        let snapshot = original["snapshot"].clone();
        let radiation = original["case"]["projection"]["radiation_recording"].is_object();
        let identity = native_runtime_identity(executable,radiation)?;
        let reuse = identity == original["runtime_identity"];
        let settings = super::super::solver_conditions::recorded_settings(&original["case"]).clone();
        let plan = if reuse {original} else {rebuild(&original,&settings,executable)?};
        let memory = estimated_memory(&plan)?;
        if memory > limits.memory_limit_mib*1024*1024
        {
            return Err(Error::Resource("첫 격자의 예상 메모리가 지정 상한을 초과합니다."));
        }
        let mut profile = initial_specification()["port_profile"].clone();
        profile["max_s11_complex_delta"] = json!(limits.max_s11_complex_delta);
        let specification = json!({"name":name,"settings":settings,"port_profile":profile,
            "field_adaptive":{"seed":source,"pin":pin,"seed_field":page["source_ref"],"physical_region":physical,
                "limits":limits,"baseline_reused":reuse}});
        let id = Uuid::new_v4();
        let case = if reuse
        {
            let mut baseline = case(&plan,reference,Some(run),None)?;
            let Operation::SolverRun {prepared_plan,..} = &self.completed_solver_job(run)?.operation else
            {
                return Err(Error::Integrity("기준 전계에 원래 계산의 준비 계획이 없습니다."));
            };
            baseline.prepared_plan = Some(prepared_plan.clone());
            baseline
        }
        else
        {
            self.register_field_case(id,&plan,None)?
        };
        let definition = json!({"schema":DEFINITION,"study_id":id,"snapshot":snapshot,"specification":specification,
            "runtime_identity":identity,"initial_plan":case.analysis_plan});
        let folder = self.solver_folder(id)?;
        let definition = self.seal_solver_file(&folder,"definition.json",&canonical_bytes(&definition)?)?;
        let entry = Study {id,name:name.to_owned(),snapshot:snapshot.clone(),specification,
            runtime_identity:identity,definition,cases:vec![case],created_at:now,state:StudyStatus::Ready,current_job:None,
            message:Some("기준 전계와 조건을 고정했습니다.".to_owned()),assessment:None};
        let response = json!({"study_id":id,"state":"ready","snapshot":snapshot,"baseline_reused":reuse});
        let mut state = self.state.clone();
        state.studies.insert(id,entry);
        state.study_receipts.insert(key, ResponseReceipt { digest, expires_at: now + RETENTION_SECONDS, response: response.clone() });
        self.publish_state(state)?;
        Ok(response)
    }

    /// @brief 실제 다음 후보 결과가 도착한 뒤에만 동일 영역의 비교와 후속 처리를 기록한다.
    pub(super) fn advance_field_study(&self, previous: &Study, updated: &mut Study, executable: Option<&Path>) -> Result<()>
    {
        self.verify_study_definition(previous)?;
        let entry = &previous.specification["field_adaptive"];
        let limits = Limits::read(&entry["limits"])?;
        let last = previous.cases.len()-1;
        let current = &previous.cases[last];
        let id = current.result_id.ok_or(Error::Integrity("필드 연구에 완료한 격자 결과가 없습니다."))?;
        let (_,actual) = self.sealed_pcb_result(id)?;
        let expected = self.verify_study_case(previous,current)?;
        if actual != expected
        {
            return Err(Error::Integrity("완료한 전계의 봉인 계획과 연구의 후보가 다릅니다."));
        }
        self.study_samples(previous,current)?;
        let mut reason = None;
        if last != 0
        {
            let pair = self.field_pair(previous,last,&actual)?;
            let proof = self.field_record(previous.id,"samples",&pair)?;
            let summary = json!({"left":last-1,"right":last,"comparison":proof,"sample_count":pair["rows"].as_array().map(Vec::len),
                "max_s11_complex_delta":pair["metrics"]["max_s11_complex_delta"],
                "worst_frequency_hz":pair["metrics"]["worst_s11_frequency_hz"],"passed":pair["pair_status"] == "passed"});
            updated.cases[last].sample_evidence = Some(summary);
            if pair["pair_status"] == "passed"
            {
                reason = Some("stability_reached");
            }
            else if last >= limits.max_rounds
            {
                reason = Some("round_limit");
            }
        }
        if reason.is_none()
        {
            let source = json!({"kind":"solver","artifact_id":id});
            let pin = self.describe_result(&source)?["pin"].clone();
            let proposal = self.adaptive_proposal(id,&actual,&entry["physical_region"],&source,&pin,&limits);
            let (proposal, physical) = match proposal
            {
                Ok(proposal) => proposal,
                Err(Error::Resource(message)) => (json!({"status":"solver_resource_limit","source":source,"pin":pin,
                    "message":message,"limits":limits,"source_mesh_sha256":plan_mesh_hash(&actual)?}),Value::Null),
                Err(error) => return Err(error),
            };
            let mut detail = proposal.clone();
            detail["physical_selection"] = physical;
            let proof = self.field_record(previous.id,"field",&detail)?;
            updated.cases[last].field_decision = Some(proof.clone());
            if proposal["status"] == "refined"
            {
                let executable = executable.ok_or(Error::Unsupported("다음 전계 격자에 원래 openEMS가 필요합니다."))?;
                let plan = rebuild(&actual,&proposal["settings"],executable)?;
                if plan["runtime_identity"] != previous.runtime_identity || proposal["next_mesh_sha256"] != plan_mesh_hash(&plan)?
                    || estimated_memory(&plan)? > limits.memory_limit_mib*1024*1024
                {
                    return Err(Error::Integrity("다음 후보의 실제 격자, 실행기 또는 메모리가 봉인 제안과 다릅니다."));
                }
                let lineage = json!({"previous_result":id,"field":proposal["source_ref"],"next_mesh_sha256":proposal["next_mesh_sha256"],
                    "source_mesh_sha256":proposal["source_mesh_sha256"],"rules_added":proposal["added_rules"].as_array().map(Vec::len),
                    "decision":proof});
                updated.cases.push(self.register_field_case(previous.id,&plan,Some(lineage))?);
                updated.message = Some(format!("직전 전계에서 선택한 {}회차 실제 격자를 해석합니다.",last+1));
                return Ok(());
            }
            reason = Some(terminal(&proposal["status"])?);
        }
        let reason = reason.ok_or(Error::Integrity("필드 연구의 종료 사유를 보존해야 합니다."))?;
        let assessment = json!({"schema":ASSESSMENT,"study_id":previous.id,"snapshot":previous.snapshot,"definition":previous.definition,
            "port_stability":if reason == "stability_reached" {"passed"} else {"not_established"},
            "radiation_mesh_stability":"not_evaluated","reference_energy_closure":"not_evaluated","reference_radiation_budget":null,
            "adaptive_mesh_decision":{"reason":reason,"completed_levels":previous.cases.len(),"max_rounds":limits.max_rounds},
            "comparisons":updated.cases.iter().filter_map(|case| case.sample_evidence.as_ref()).collect::<Vec<_>>(),
            "case_result_ids":updated.cases.iter().map(|case| case.result_id).collect::<Vec<_>>(),
            "physical_region":entry["physical_region"],"scope":"observed_single_drive_s11_on_common_frequencies",
            "physics_validated":false,"fabrication_validated":false,"measurement_validated":false});
        updated.assessment = Some(self.field_record(previous.id,"assessment",&assessment)?);
        updated.state = StudyStatus::Completed;
        updated.message = Some(meaning(reason).to_owned());
        Ok(())
    }

    pub(super) fn adaptive_sample_comparison(&self, study: &Study, right: usize) -> Result<Value>
    {
        let cases = &study.cases[right-1..=right];
        let reference = cases[1].sample_evidence.as_ref().ok_or(Error::Conflict("두 원래 전계 결과의 복소 비교가 끝나지 않았습니다."))?;
        let raw = self.read_artifact_reference(&reference["comparison"],60*1024)?;
        let mut value: Value = serde_json::from_slice(&raw)?;
        if canonical_bytes(&value)? != raw || value["study_id"] != json!(study.id)
            || value["source_revision"] != study.snapshot["revision_id"] || value["result_ids"] != json!([cases[0].result_id,cases[1].result_id])
        {
            return Err(Error::Integrity("필드 연구의 복소 비교와 원래 인접 결과가 다릅니다."));
        }
        value.as_object_mut().expect("보존된 표본 비교는 객체입니다.").remove("metrics");
        Ok(value)
    }

    /// @brief 다음 후보의 격자 해시가 당시 선택한 실제 전계 제안과 같은지 확인한다.
    pub(super) fn verify_field_lineage(&self, lineage: &Value, plan: &Value) -> Result<()>
    {
        let sealed = self.read_artifact_reference(&lineage["decision"],256*1024)?;
        let proposal: Value = serde_json::from_slice(&sealed)?;
        if canonical_bytes(&proposal)? != sealed || proposal["status"] != "refined"
            || proposal["source_ref"] != lineage["field"] || proposal["next_mesh_sha256"] != lineage["next_mesh_sha256"]
            || proposal["source_mesh_sha256"] != lineage["source_mesh_sha256"]
            || proposal["source"]["artifact_id"] != lineage["previous_result"] || lineage["next_mesh_sha256"] != plan_mesh_hash(plan)?
        {
            return Err(Error::Integrity("다음 계산 계획이 봉인한 국부 격자 제안과 다릅니다."));
        }
        Ok(())
    }

    fn field_pair(&self, study: &Study, index: usize, right: &Value) -> Result<Value>
    {
        let before = &study.cases[index-1];
        let after = &study.cases[index];
        let lineage = after.refinement.as_ref().ok_or(Error::Integrity("추가 격자가 선택한 원래 전계 근거가 없습니다."))?;
        let left = self.verify_study_case(study,before)?;
        if before.result_id != serde_json::from_value::<Option<Uuid>>(lineage["previous_result"].clone())?
            || lineage["source_mesh_sha256"] != plan_mesh_hash(&left)? || lineage["next_mesh_sha256"] != plan_mesh_hash(right)?
            || physical_settings(&left) != physical_settings(right)
        {
            return Err(Error::Integrity("인접 사례에서 선택한 격자 또는 공통 물리 조건이 다릅니다."));
        }
        let left = self.study_samples(study,before)?;
        let right = self.study_samples(study,after)?;
        let profile = &study.specification["port_profile"];
        let values = compare(&left,&right,profile,true)?;
        Ok(json!({"study_id":study.id,"source_revision":study.snapshot["revision_id"],
            "result_ids":[before.result_id,after.result_id],"grid_mm":[before.grid_mm,after.grid_mm],
            "max_s11_complex_delta":profile["max_s11_complex_delta"],"rows":values["frequency_rows"],"metrics":values["metrics"],
            "pair_status":if values["complex_s11_passed"] == true {"passed"} else {"failed"}}))
    }

    fn adaptive_proposal(&self, id: Uuid, plan: &Value, region: &Value, source: &Value, pin: &Value, limits: &Limits)
        -> Result<(Value,Value)>
    {
        let selection = self.select_physical_field(id,plan,region)?;
        let page = self.region_page(id,&selection)?;
        let physical = region::anchor(&page)?;
        let mut input = selection;
        input["source"] = source.clone();
        input["pin"] = pin.clone();
        input["threshold_fraction"] = json!(limits.threshold_fraction);
        input["max_rules"] = json!(limits.max_rules);
        input["memory_limit_mib"] = json!(limits.memory_limit_mib);
        Ok((self.field_refinement(&input)?,physical))
    }

    fn register_field_case(&self, study: Uuid, plan: &Value, lineage: Option<Value>) -> Result<StudyCase>
    {
        let artifact = self.field_record(study,"plan",plan)?;
        let reference = json!({"plan_id":plan["plan_id"],"content_hash":canonical_hash(plan)?,"artifact":artifact});
        case(plan,reference,None,lineage)
    }

    fn field_record(&self, study: Uuid, role: &str, value: &Value) -> Result<Value>
    {
        let digest = canonical_hash(value)?;
        let folder = self.solver_folder(study)?;
        self.seal_solver_file(&folder,&format!("{role}-{digest}.json"),&canonical_bytes(value)?)
    }
}

fn case(plan: &Value, analysis_plan: Value, result_id: Option<Uuid>, refinement: Option<Value>) -> Result<StudyCase>
{
    let grid_mm = plan["case"]["settings"]["auto_mesh"]["grid_mm"].as_f64()
        .ok_or(Error::Unsupported("필드 연구는 실제 모델 범위를 기록한 자동 격자를 사용합니다."))?;
    Ok(StudyCase {grid_mm,analysis_plan,estimated_memory_bytes:estimated_memory(plan)?,prepared_plan:None,result_id,
        attempts:Vec::new(),refinement,sample_evidence:None,field_decision:None})
}

fn exact(value: &Value, keys: &[&str]) -> bool
{
    value.as_object().is_some_and(|object| object.len() == keys.len() && keys.iter().all(|key| object.contains_key(*key)))
}

fn rebuild(previous: &Value, settings: &Value, executable: &Path) -> Result<Value>
{
    let source = &previous["source_semantics"];
    if settings["schema"] == crate::solver::NATIVE_PCB_PROFILE
    {
        return make_native_plan(previous["snapshot"].clone(),source.clone(),settings.clone(),executable);
    }
    let native = super::super::solver_preview::native_settings(source,settings)?;
    make_public_pcb_plan(previous["snapshot"].clone(),source.clone(),native,settings,executable)
}

pub(super) fn plan_mesh_hash(plan: &Value) -> Result<String>
{
    let mesh = serde_json::from_value(plan["case"]["native"]["mesh_mm"].clone())?;
    super::super::field_refinement::mesh_hash(&mesh)
}

fn physical_settings(plan: &Value) -> Value
{
    let mut copy = plan["case"]["settings"].clone();
    if let Some(options) = copy.get_mut("auto_mesh").and_then(Value::as_object_mut)
    {
        options.remove("local_mesh");
    }
    copy
}

fn terminal(status: &Value) -> Result<&'static str>
{
    match status.as_str()
    {
        Some("memory_limit") => Ok("memory_limit"),
        Some("rule_limit") => Ok("rule_limit"),
        Some("no_eligible_change") => Ok("no_eligible_change"),
        Some("unchanged_mesh") => Ok("unchanged_mesh"),
        Some("solver_resource_limit") => Ok("solver_resource_limit"),
        _ => Err(Error::Integrity("필드 연구의 제안 상태를 확인할 수 없습니다.")),
    }
}

fn meaning(reason: &str) -> &'static str
{
    match reason
    {
        "stability_reached" => "모든 공통 주파수에서 복소 S11 변화 허용값을 충족했습니다.",
        "round_limit" => "지정한 반복 횟수에 도달했습니다.",
        "memory_limit" => "다음 격자의 예상 메모리가 지정 상한을 넘었습니다.",
        "rule_limit" => "국부 격자 규칙 상한에 도달했습니다.",
        "no_eligible_change" => "선택 영역에서 변화 기준을 넘는 구간을 찾지 못했습니다.",
        "unchanged_mesh" => "규칙을 적용한 다음 격자에서 점 수가 늘지 않았습니다.",
        _ => "기록 표본 또는 계산 격자가 자원 상한에 도달했습니다.",
    }
}
