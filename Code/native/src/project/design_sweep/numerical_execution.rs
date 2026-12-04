//! @brief 봉인한 수치 후보를 공통 CSXCAD 준비와 openEMS 작업에 연결한다.

use super::*;
use super::execution::{SweepOutcome, SweepRecord, assess_targets, diagnostic, read_result, result_file};
use super::numerical_preview::NumericalCandidates;
use super::storage::SavedDesignSweep;
use crate::project::study::{StudyStatus, estimated_memory, native_pcb_settings};
use crate::solver::{make_native_plan, native_runtime_identity};

const MAX_ATTEMPTS: usize = 24;

#[derive(Clone,Deserialize,Serialize)]
pub(super) struct NativeCandidate
{
    ordinal: usize,
    plan: Value,
    prepared: Option<Value>,
    pub(super) owner: Option<Uuid>,
    attempts: Vec<Value>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    solve_bytes: Option<u64>,
}

pub(super) enum Advance
{
    Waiting,
    Updated,
    Admit(Uuid,Job),
}

impl Project
{
    /// @brief 등록할 때 사용한 실행 파일과 선택한 방사 변환기를 다시 확인한다.
    pub(super) fn check_numerical_runtime(&self, definition: &Value, executable: Option<&Path>) -> Result<()>
    {
        let path = executable.ok_or(Error::Unsupported("수치 스윕 실행에는 구성한 openEMS가 필요합니다."))?;
        let radiation = definition["specification"]["settings"]["radiation"].is_object();
        if native_runtime_identity(path,radiation)? != definition["runtime_identity"]
        {
            return Err(Error::Version("봉인한 수치 연구의 openEMS 또는 NF2FF가 현재 실행 파일과 다릅니다."));
        }
        Ok(())
    }

    /// @brief 현재 후보의 작업을 수확하거나 다음 준비·실행을 한 건만 접수한다.
    pub(super) fn advance_numerical(&self, id: Uuid, entry: &mut SavedDesignSweep, executable: Option<&Path>, now: i64)
        -> Result<Advance>
    {
        let (definition,source) = self.design_sweep_baseline(id,entry)?;
        let budget = &definition["specification"]["budget"];
        if let Some(owner) = entry.run.native_candidate.as_ref().and_then(|candidate| candidate.owner)
        {
            let job = self.state.jobs.get(&owner).ok_or(Error::Integrity("수치 연구가 접수한 작업이 없습니다."))?;
            return self.absorb_numerical(id,entry,&definition,&source,job);
        }
        self.check_numerical_runtime(&definition,executable)?;
        if self.has_solver_work()
        {
            return Ok(Advance::Waiting);
        }
        let ordinal = entry.run.records.len();
        let cases = NumericalCandidates::parse(&source,&definition["specification"])?;
        if cases.input.count != entry.count
        {
            return Err(Error::Integrity("봉인 수치 연구의 후보 개수가 다릅니다."));
        }
        let (mut row,settings) = cases.candidate(ordinal)?;
        if entry.run.native_candidate.is_none()
        {
            if row["validation_status"] != "valid"
            {
                finish_invalid(&mut row);
                self.publish_numerical_record(id,entry,budget,row,BTreeMap::new())?;
                return Ok(Advance::Updated);
            }
            let reused = entry.run.records.iter().rev().find(|(_,record)| {
                record.outcome == SweepOutcome::Completed && record.evaluation_key == row["evaluation_key"]
            });
            if let Some((&previous,_)) = reused
            {
                let old = self.read_sweep_record(id,entry,previous)?.ok_or(Error::Integrity("재사용할 네이티브 후보가 없습니다."))?;
                read_result(self,id,&old["results"]["dataset"])?;
                read_result(self,id,&old["results"]["assessment"])?;
                let mut diagnostics = read_result(self,id,&old["results"]["diagnostics"])?;
                diagnostics["items"].as_array_mut().ok_or(Error::Integrity("재사용할 수치 후보의 진단 목록이 없습니다."))?
                    .push(json!({"code":"I_REUSED","source_ordinal":previous,"original_candidate_preserved":true}));
                row["results"] = old["results"].clone();
                row["state"] = json!("completed");
                row["outcome"] = old["outcome"].clone();
                row["cached_from_ordinal"] = json!(previous);
                let folder = format!("{}/sweeps/{id}/candidates/{ordinal}",self.api_path()?);
                let mut files = BTreeMap::new();
                row["results"]["diagnostics"] = result_file(&mut files,&folder,"diagnostics",&diagnostics)?;
                self.publish_numerical_record(id,entry,budget,row,files)?;
                return Ok(Advance::Updated);
            }
            let path = executable.expect("검사한 네이티브 런타임");
            let plan = self.numerical_plan(id,ordinal,&entry.snapshot,&source,&definition,&settings,path);
            let plan = match plan
            {
                Ok(plan) => plan,
                Err(error @ (Error::Unsupported(_) | Error::Geometry(_) | Error::Connectivity(_) |
                    Error::Schema(_) | Error::Unit(_) | Error::Numeric(_) | Error::Resource(_) | Error::MaterialUnknown(_) | Error::MaterialRange(_))) =>
                {
                    let message = error.to_string();
                    let (code,detail) = message.split_once(' ').expect("정의한 도메인 오류");
                    row["validation_status"] = json!(if code == "E_UNSUPPORTED" {"unsupported"} else {"invalid"});
                    row["diagnostics"] = json!([diagnostic(code,detail)]);
                    finish_invalid(&mut row);
                    self.publish_numerical_record(id,entry,budget,row,BTreeMap::new())?;
                    return Ok(Advance::Updated);
                }
                Err(error) => return Err(error),
            };
            if estimated_memory(&plan)? > budget["ram_bytes"].as_u64().unwrap_or(0)
            {
                return Err(Error::Resource("수치 후보의 격자 RAM 추정이 연구 예산을 초과했습니다."));
            }
            let bytes = canonical_bytes(&plan)?;
            if bytes.len() as u64 > disk_remaining(entry,budget)
            {
                return Err(Error::Resource("수치 후보의 불변 분석 계획이 연구 디스크 예산을 초과했습니다."));
            }
            let uri = format!("{}/sweeps/{id}/candidates/{ordinal}/analysis-plan.json",self.api_path()?);
            let artifact = crate::project::network_import::reference(&uri,&bytes);
            self.seal_project_source(&uri,&bytes)?;
            let reference = json!({"plan_id":plan["plan_id"],"content_hash":canonical_hash(&plan)?,"artifact":artifact});
            entry.run.bytes += bytes.len() as u64;
            entry.run.native_candidate = Some(NativeCandidate {ordinal,plan:reference,prepared:None,owner:None,attempts:Vec::new(),solve_bytes:None});
            return Ok(Advance::Updated);
        }

        let current = entry.run.native_candidate.as_ref().expect("계획을 봉인한 수치 후보");
        if current.ordinal != ordinal || current.attempts.len() >= MAX_ATTEMPTS
            || self.state.jobs.len() >= MAX_JOBS || self.receipt_count() >= MAX_RECEIPTS
        {
            return Err(Error::Resource("수치 후보의 작업 또는 시도 보존 상한에 도달했습니다."));
        }
        let plan = self.read_solver_artifact(&current.plan)?;
        if plan["snapshot"] != entry.snapshot || plan["runtime_identity"] != definition["runtime_identity"]
        {
            return Err(Error::Integrity("수치 후보의 봉인 해석 계획이 개정 또는 실행 환경과 다릅니다."));
        }
        let time = budget["wall_seconds"].as_f64().unwrap_or(0.) - entry.run.wall_seconds;
        let maximum = plan["resource_estimate"]["max_wall_time_seconds"].as_f64().unwrap_or(0.);
        let seconds = time.min(maximum);
        if seconds <= 0.
        {
            return Err(Error::Resource("수치 연구의 누적 실행 시간 예산을 소진했습니다."));
        }
        let limit = disk_remaining(entry,budget);
        if limit == 0
        {
            return Err(Error::Resource("수치 연구의 디스크 예산을 소진했습니다."));
        }
        let (phase,operation) = if let Some(prepared) = &current.prepared
        {
            if entry.run.native_solves >= budget["max_native_solves"].as_u64().unwrap_or(0)
            {
                return Err(Error::Resource("수치 연구의 실제 해석 횟수 예산을 소진했습니다."));
            }
            self.verify_study_preparation(prepared,seconds,executable)?;
            entry.run.native_solves += 1;
            ("solve",Operation::SolverRun {prepared_plan:prepared.clone(),budget_seconds:seconds,raw_result_id:None})
        }
        else
        {
            ("prepare",Operation::SolverPrepare {analysis_plan:current.plan.clone(),prepared_id:Uuid::new_v4(),budget_seconds:seconds})
        };
        let digest = canonical_hash(&json!([id,ordinal,phase,current.attempts.len()]))?;
        let revision = super::preview_input::identity(&entry.snapshot["revision_id"])?;
        let mut job = Job::accept(digest,Some(revision),operation,now);
        job.output_limit_bytes = Some(limit);
        let owner = Uuid::new_v4();
        let current = entry.run.native_candidate.as_mut().expect("접수할 수치 후보");
        current.owner = Some(owner);
        current.attempts.push(json!({"job_id":job.id,"phase":phase}));
        entry.run.status = StudyStatus::Running;
        Ok(Advance::Admit(owner,job))
    }

    fn numerical_plan(&self, id: Uuid, ordinal: usize, snapshot: &Value, source: &Value, definition: &Value,
        settings: &Value, executable: &Path) -> Result<Value>
    {
        if settings.get("power_balance").is_some()
        {
            return Err(Error::Unsupported("선언한 독립 전력 수지 기준의 수치 스윕 실행은 아직 지원하지 않습니다."));
        }
        let spec = &definition["specification"];
        let selected = spec["target_ids"].as_array().expect("봉인한 목표 목록");
        let rules = source["targets"].as_array().into_iter().flatten().any(|target| {
            selected.contains(&target["id"]) && !target["constraints"]["manufacturing_profile_id"].is_null()
        });
        if rules || source["connections"].as_array().is_some_and(|rows| !rows.is_empty())
            || source["pcb"]["keepouts"].as_array().is_some_and(|rows| !rows.is_empty())
        {
            return Err(Error::Unsupported("선언한 연결·제조 규칙 또는 금지구역의 네이티브 스윕 실행 검사가 아직 연결되지 않았습니다."));
        }
        let native = native_pcb_settings(settings,spec["name"].as_str().expect("봉인한 수치 연구 이름"))?;
        let mut plan = make_native_plan(snapshot.clone(),source.clone(),native,executable)?;
        if plan["runtime_identity"] != definition["runtime_identity"]
        {
            return Err(Error::Version("후보 해석 계획의 엔진 또는 변환기 확인값이 바뀌었습니다."));
        }
        plan["plan_id"] = json!(Uuid::new_v5(&id,format!("numerical-plan:{ordinal}").as_bytes()));
        Ok(plan)
    }

    pub(super) fn absorb_numerical(&self, id: Uuid, entry: &mut SavedDesignSweep, definition: &Value, source: &Value, job: &Job)
        -> Result<Advance>
    {
        let candidate = entry.run.native_candidate.as_ref().expect("작업의 수치 후보").clone();
        let cancelled = entry.run.status == StudyStatus::CancelRequested;
        match job.state()
        {
            "completed" =>
            {
                let result = &job.events.last().expect("완료한 작업 이벤트")["operation_result"];
                match &job.operation
                {
                    Operation::SolverPrepare {analysis_plan,..} if *analysis_plan == candidate.plan =>
                    {
                        let bytes = job.artifacts.iter().try_fold(0_u64,|total,artifact| {
                            let size = artifact["bytes"].as_u64().ok_or(Error::Integrity("준비 산출물 크기가 없습니다."))?;
                            total.checked_add(size).ok_or(Error::Resource("준비 산출물 크기의 합이 너무 큽니다."))
                        })?;
                        let prepared = &result["prepared_plan"];
                        if self.read_solver_artifact(prepared)?["analysis_plan"] != candidate.plan
                        {
                            return Err(Error::Integrity("준비 작업은 봉인한 후보 분석 계획에 속해야 합니다."));
                        }
                        entry.run.bytes += bytes;
                        let current = entry.run.native_candidate.as_mut().expect("준비한 수치 후보");
                        current.prepared = Some(prepared.clone());
                        current.owner = None;
                    }
                    Operation::SolverRun {prepared_plan,..} if Some(prepared_plan) == candidate.prepared.as_ref()
                            && result["artifact_id"] == json!(job.run_id) && result["snapshot"] == entry.snapshot =>
                    {
                        let bytes = result["storage_bytes"].as_u64().ok_or(Error::Integrity("네이티브 실행의 실제 보존 크기가 없습니다."))?;
                        let current = entry.run.native_candidate.as_mut().expect("실행한 수치 후보");
                        if current.solve_bytes.is_none()
                        {
                            current.solve_bytes = Some(bytes);
                            entry.run.bytes += bytes;
                        }
                        else if current.solve_bytes != Some(bytes)
                        {
                            return Err(Error::Integrity("수치 후보에 계상한 보존 바이트가 실제 실행과 다릅니다."));
                        }
                        self.finish_numerical_result(id,entry,definition,source,job,&candidate)?;
                        entry.run.native_candidate = None;
                    }
                    _ => return Err(Error::Integrity("완료한 네이티브 작업이 후보의 봉인 참조와 다릅니다.")),
                }
                if cancelled
                {
                    entry.run.settle(StudyStatus::Cancelled,"현재 작업의 종료와 봉인한 후보를 확인했습니다.".to_owned());
                }
            }
            "failed" if !cancelled && job.events.last().is_some_and(|event| {
                matches!(event["error"]["code"].as_str(),Some("E_SOLVER" | "E_GEOMETRY" | "E_UNIT" | "E_NUMERIC" | "E_CONNECTIVITY"))
            }) =>
            {
                let event = job.events.last().expect("실패 작업의 오류 이벤트");
                let code = event["error"]["code"].as_str().expect("후보 계산 오류 코드");
                let message = event["error"]["message_ko"].as_str().unwrap_or("네이티브 해석 후보 계산에 실패했습니다.");
                let cases = NumericalCandidates::parse(source,&definition["specification"])?;
                let mut row = cases.row(candidate.ordinal)?;
                row["state"] = json!("failed");
                row["outcome"] = json!("solver_failed");
                row["attempts"] = json!(candidate.attempts);
                row["analysis_plan"] = candidate.plan.clone();
                row["snapshot"] = entry.snapshot.clone();
                row["diagnostics"].as_array_mut().expect("후보의 진단 목록").push(diagnostic(code,message));
                self.publish_numerical_record(id,entry,&definition["specification"]["budget"],row,BTreeMap::new())?;
                entry.run.native_candidate = None;
            }
            "failed" | "cancelled" | "interrupted" =>
            {
                entry.run.native_candidate.as_mut().expect("종료한 수치 후보").owner = None;
                let event = job.events.last().expect("수치 작업 종료 이벤트");
                let status = match job.state()
                {
                    _ if cancelled => StudyStatus::Cancelled,
                    "cancelled" => StudyStatus::Cancelled,
                    "interrupted" => StudyStatus::Interrupted,
                    "failed" if event["error"]["code"] == "E_RESOURCE" => StudyStatus::Blocked,
                    _ => StudyStatus::Failed,
                };
                let message = event["error"]["message_ko"].as_str().unwrap_or("진행 중인 수치 후보의 작업 종료를 확인했습니다.");
                if matches!(status,StudyStatus::Failed | StudyStatus::Blocked)
                {
                    entry.run.stop_reason = Some(message.to_owned());
                }
                entry.run.settle(status,message.to_owned());
            }
            _ => return Ok(Advance::Waiting),
        }
        Ok(Advance::Updated)
    }

    fn finish_numerical_result(&self, id: Uuid, entry: &mut SavedDesignSweep, definition: &Value, source: &Value,
        job: &Job, candidate: &NativeCandidate) -> Result<()>
    {
        let data = self.openems_network(job.run_id)?;
        let cases = NumericalCandidates::parse(source,&definition["specification"])?;
        let mut row = cases.row(candidate.ordinal)?;
        let folder = format!("{}/sweeps/{id}/candidates/{}",self.api_path()?,candidate.ordinal);
        let mut files = BTreeMap::new();
        let assessments = assess_targets(source,&definition["specification"],&data)?;
        let evaluated = assessments.iter().any(|report| report["status"] != "not_evaluated");
        row["results"]["dataset"] = result_file(&mut files,&folder,"dataset",&data)?;
        row["results"]["assessment"] = result_file(&mut files,&folder,"assessment",&json!({
            "schema":"rfad.sweep-assessments/0.1","assessments":assessments,"continuous_band_verified":false,"physics_validated":false}))?;
        row["results"]["diagnostics"] = result_file(&mut files,&folder,"diagnostics",&json!({
            "schema":"rfad.sweep-diagnostics/0.1","items":row["diagnostics"],"raw_artifact_id":job.run_id}))?;
        row["analysis_plan"] = candidate.plan.clone();
        row["snapshot"] = entry.snapshot.clone();
        row["attempts"] = json!(candidate.attempts);
        row["state"] = json!("completed");
        row["outcome"] = json!(if evaluated {"evaluated"} else {"not_evaluated"});
        let budget = &definition["specification"]["budget"];
        self.publish_numerical_record(id,entry,budget,row,files)
    }

    fn publish_numerical_record(&self, id: Uuid, entry: &mut SavedDesignSweep, budget: &Value, mut row: Value,
        mut files: BTreeMap<String,Vec<u8>>) -> Result<()>
    {
        let ordinal = entry.run.records.len();
        let folder = format!("{}/sweeps/{id}/candidates/{ordinal}",self.api_path()?);
        row["study_id"] = json!(id);
        row["phase"] = json!("done");
        row["convergence_state"] = json!("not_established");
        row["physics_validated"] = json!(false);
        let outcome = serde_json::from_value(row["state"].clone())?;
        let artifact = result_file(&mut files,&folder,"record",&row)?;
        let bytes: u64 = files.values().map(|raw| raw.len() as u64).sum();
        if bytes > disk_remaining(entry,budget)
        {
            return Err(Error::Resource("수치 후보 결과의 보존 비용이 연구 디스크 예산을 초과했습니다."));
        }
        for (path,raw) in &files
        {
            self.seal_project_source(path,raw)?;
        }
        entry.run.bytes += bytes;
        entry.run.records.insert(ordinal,SweepRecord {outcome,evaluation_key:row["evaluation_key"].clone(),artifact});
        entry.run.message = Some("고정 개정의 수치 후보와 게시 결과를 보존했습니다.".to_owned());
        Ok(())
    }
}

fn disk_remaining(entry: &SavedDesignSweep, budget: &Value) -> u64
{
    budget["disk_bytes"].as_u64().unwrap_or(0).saturating_sub(entry.disk_bytes.saturating_add(entry.run.bytes))
}

fn finish_invalid(row: &mut Value)
{
    let unsupported = row["validation_status"] == "unsupported";
    let outcome = if unsupported
    {
        ("skipped","unsupported")
    }
    else if row["diagnostics"].as_array().is_some_and(|items| items.iter().any(|item| item["code"] == "E_GEOMETRY"))
    {
        ("failed","invalid_geometry")
    }
    else
    {
        ("failed","invalid_input")
    };
    row["state"] = json!(outcome.0);
    row["outcome"] = json!(outcome.1);
    row["evaluation_key"] = Value::Null;
}
