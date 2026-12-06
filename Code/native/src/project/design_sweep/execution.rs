//! @brief 외부 회로 스윕을 후보 단위로 실행하며 완료 결과와 중단 상태를 봉인한다.

use super::circuit_preview::{physical_model, planned_circuit_row, sweep_engine};
use super::preview_input::SweepInput;
use super::native_execution::{Advance, NativeCandidate};
use super::numerical_preview::numerical_engine;
use super::grid_preview::grid_engine;
use super::storage::{SavedDesignSweep, SweepKind};
use super::*;
use crate::project::network_import::{calculate_sweep_network, reference};
use crate::project::network_page::NetworkPage;
use crate::project::study::{StudyControl, StudyStatus};

const CANDIDATE_BYTES: u64 = 8 * 1024 * 1024;
const CANCEL_MESSAGE: &str = "완료 후보를 보존하고 현재 작업의 실제 종료를 확인합니다.";
const DONE_MESSAGE: &str = "완료 결과와 미평가/실패 근거를 보존했습니다. 제작/측정 검증은 미확립입니다.";

#[derive(Clone,Copy,Deserialize,Eq,PartialEq,Serialize)]
#[serde(rename_all="snake_case")]
pub(super) enum SweepOutcome
{
    Completed,
    Failed,
    Skipped,
}

#[derive(Clone,Deserialize,Serialize)]
pub(super) struct SweepRecord
{
    pub outcome: SweepOutcome,
    pub(super) evaluation_key: Value,
    pub(super) artifact: Value,
}

#[derive(Clone,Default,Deserialize,Serialize)]
pub(super) struct SweepRun
{
    pub status: StudyStatus,
    pub wall_seconds: f64,
    pub bytes: u64,
    pub records: BTreeMap<usize,SweepRecord>,
    pub message: Option<String>,
    pub stop_reason: Option<String>,
    active_since: Option<i64>,
    #[serde(default,skip_serializing_if="is_zero")]
    pub(super) native_solves: u64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) native_candidate: Option<NativeCandidate>,
}

fn is_zero(value: &u64) -> bool
{
    *value == 0
}

impl SweepRun
{
    fn charge(&mut self, now: i64)
    {
        if let Some(since) = self.active_since
        {
            self.wall_seconds += now.saturating_sub(since).max(0) as f64;
            self.active_since = Some(now.max(since));
        }
    }

    pub(super) fn settle(&mut self, status: StudyStatus, message: String)
    {
        self.status = status;
        self.active_since = None;
        self.message = Some(message);
    }
}

impl Project
{
    pub(crate) fn has_design_sweep_work(&self) -> bool
    {
        self.state.design_sweeps.values().any(SavedDesignSweep::has_active_work)
    }

    /// @brief 실제 실행 슬롯과 원래 시간 예산을 조회 시점에도 적용한다.
    pub(super) fn sweep_actions(&self, entry: &SavedDesignSweep, budget: &Value, definition: &Value, executable: Option<&Path>) -> Value
    {
        let status = entry.run.status;
        let engine = &definition["engine_identity"];
        let matches = match entry.kind
        {
            SweepKind::CircuitSweep => *engine == sweep_engine(),
            SweepKind::NumericalStudy => *engine == numerical_engine() && self.check_sweep_runtime(definition,executable).is_ok(),
            SweepKind::GridSweep => *engine == grid_engine() && self.check_sweep_runtime(definition,executable).is_ok(),
        };
        let startable = entry.run.wall_seconds < budget["wall_seconds"].as_f64().unwrap_or(0.)
            && matches && !self.has_design_sweep_work() && !self.has_study_work() && !self.has_solver_work();
        json!({"start":status==StudyStatus::Ready && startable,"cancel":status.active() || status==StudyStatus::Ready,
            "resume":resumable(status) && startable,"recipe":true,"replay":true,"export":true,"rank":false})
    }

    /// @brief 대기·재개·취소의 영수증을 저장한 다음 후보를 별도 작업으로 진행한다.
    pub(crate) fn control_design_sweep(&mut self, request: StudyControl<'_>, executable: Option<&Path>, other_busy: bool, now: i64) -> Result<Value>
    {
        let key = external_key(request.epoch,request.key)?;
        if let Some(record) = self.state.study_receipts.get(&key)
        {
            check_cached_request(record.expires_at,&record.digest,&request.digest,now)?;
            return Ok(record.response.clone());
        }
        self.reject_other_response_key(key,&request.digest,now)?;
        if self.state.receipts.contains_key(&key) || self.state.jobs.contains_key(&key)
        {
            return Err(Error::Conflict("같은 요청 키를 다른 명령에 사용할 수 없습니다."));
        }
        self.check_epoch(request.epoch,now)?;
        if self.receipt_count() >= MAX_RECEIPTS
        {
            return Err(Error::Resource("연구 영수증의 보존 상한을 초과했습니다."));
        }
        let entry = self.design_sweep(request.id)?;
        let status = entry.run.status;
        let mut state = self.state.clone();
        let run = &mut state.design_sweeps.get_mut(&request.id).expect("등록한 스윕").run;
        match request.method
        {
            "sweep.cancel" if status == StudyStatus::Ready =>
                run.settle(StudyStatus::Cancelled,CANCEL_MESSAGE.to_owned()),
            "sweep.cancel" if status.active() =>
            {
                run.charge(now);
                run.status = StudyStatus::CancelRequested;
                run.message = Some(CANCEL_MESSAGE.to_owned());
                if let Some(owner) = run.native_candidate.as_ref().and_then(|case| case.owner)
                {
                    let job = state.jobs.get_mut(&owner).ok_or(Error::Integrity("수치 연구의 취소 대상 작업이 없습니다."))?;
                    if job.state() == "queued"
                    {
                        job.cancel_queued(CANCEL_MESSAGE,now);
                    }
                    else if job.operation.uses_native_worker() && matches!(job.state(),"preparing" | "running" | "postprocessing")
                    {
                        job.add_event("cancel_requested",now,Some(("reason",json!(CANCEL_MESSAGE))));
                    }
                }
            }
            "sweep.start" | "sweep.resume" =>
            {
                let can_start = request.method == "sweep.start" && status == StudyStatus::Ready;
                let can_resume = request.method == "sweep.resume" && resumable(status);
                if !(can_start || can_resume) || other_busy || self.has_design_sweep_work() || self.has_study_work() || self.has_solver_work()
                {
                    return Err(Error::Conflict("현재 연구 상태에서 실행 또는 재개할 수 없습니다."));
                }
                let (definition,_) = self.design_sweep_baseline(request.id,entry)?;
                let engine = match entry.kind
                {
                    SweepKind::CircuitSweep => sweep_engine(),
                    SweepKind::NumericalStudy =>
                    {
                        self.check_sweep_runtime(&definition,executable)?;
                        numerical_engine()
                    }
                    SweepKind::GridSweep =>
                    {
                        self.check_sweep_runtime(&definition,executable)?;
                        grid_engine()
                    }
                };
                if definition["engine_identity"] != engine
                {
                    return Err(Error::Conflict("연구의 제어·계산 원문이 현재 엔진과 다릅니다."));
                }
                if entry.run.wall_seconds >= definition["specification"]["budget"]["wall_seconds"].as_f64().unwrap_or(0.)
                {
                    return Err(Error::Conflict("저장한 누적 실행 시간 예산을 소진했습니다."));
                }
                self.verify_sweep_records(request.id,entry)?;
                run.status = if can_start {StudyStatus::Running} else {StudyStatus::Resuming};
                run.active_since = Some(now);
                run.stop_reason = None;
                run.message = Some("고정한 원본과 누적 예산으로 후보를 진행합니다.".to_owned());
            }
            _ => return Err(Error::Conflict("현재 연구 상태에서 해당 동작을 수행할 수 없습니다.")),
        }
        let response = json!({"study_id":request.id,"state":run.status});
        state.study_receipts.insert(key,ResponseReceipt {digest:request.digest,expires_at:now+RETENTION_SECONDS,response:response.clone()});
        self.publish_state(state)?;
        Ok(response)
    }

    /// @brief 한 번에 한 후보만 실행하고 게시 뒤에는 다음 요청에서 취소할 수 있게 한다.
    pub(crate) fn tick_design_sweep(&mut self, executable: Option<&Path>, now: i64) -> Result<()>
    {
        let Some((&id,entry)) = self.state.design_sweeps.iter().find(|(_,entry)| entry.run.status.active()) else
        {
            return Ok(());
        };
        let mut updated = entry.clone();
        updated.run.charge(now);
        let mut admission = None;
        let current_job = updated.run.native_candidate.as_ref().and_then(|case| case.owner);
        if updated.run.status == StudyStatus::CancelRequested && current_job.is_none()
        {
            updated.run.settle(StudyStatus::Cancelled,DONE_MESSAGE.to_owned());
        }
        else if updated.run.records.len() >= updated.count
        {
            updated.run.settle(StudyStatus::Completed,DONE_MESSAGE.to_owned());
        }
        else
        {
            let next = match updated.kind
            {
                SweepKind::CircuitSweep => self.run_one_sweep_candidate(id,&mut updated).map(|()| Advance::Updated),
                SweepKind::NumericalStudy | SweepKind::GridSweep => self.advance_native_sweep(id,&mut updated,executable,now),
            };
            match next
            {
                Ok(Advance::Waiting) => return Ok(()),
                Ok(Advance::Updated) => (),
                Ok(Advance::Admit(owner,job)) => admission = Some((owner,job)),
                Err(error) =>
                {
                    let message = error.to_string();
                    updated.run.stop_reason = Some(message.clone());
                    updated.run.settle(StudyStatus::Blocked,message);
                }
            }
        }
        let mut state = self.state.clone();
        state.design_sweeps.insert(id,updated);
        if let Some((owner,job)) = admission
        {
            state.jobs.insert(owner,job);
        }
        self.publish_state(state)
    }

    /// @brief 정상 종료와 재열기에서 마지막 봉인 후보까지만 기록하고 명시적 재개를 기다린다.
    pub(crate) fn park_design_sweeps(&mut self, now: i64) -> Result<()>
    {
        if !self.has_design_sweep_work()
        {
            return Ok(());
        }
        let owners: Vec<_> = self.state.design_sweeps.values().filter(|entry| entry.run.status.active())
            .filter_map(|entry| entry.run.native_candidate.as_ref()?.owner).collect();
        for owner in owners
        {
            self.recover_published_solver(owner,now)?;
        }
        let mut state = self.state.clone();
        for (&id,entry) in state.design_sweeps.iter_mut().filter(|(_,entry)| entry.run.status.active())
        {
            entry.run.charge(now);
            if let Some(owner) = entry.run.native_candidate.as_ref().and_then(|case| case.owner)
            {
                let job = state.jobs.get_mut(&owner).ok_or(Error::Integrity("중단할 수치 후보 작업이 없습니다."))?;
                if matches!(job.state(),"queued" | "preparing" | "running" | "postprocessing" | "cancel_requested")
                {
                    let status = if entry.run.status == StudyStatus::CancelRequested {"cancelled"} else {"interrupted"};
                    job.add_event(status,now,Some(("reason",json!("수치 연구의 호스트가 종료되었습니다."))));
                }
                let (definition,document) = self.design_sweep_baseline(id,entry)?;
                if let Err(error) = self.absorb_native_sweep(id,entry,&definition,&document,job)
                {
                    let message = error.to_string();
                    entry.run.stop_reason = Some(message.clone());
                    entry.run.settle(StudyStatus::Blocked,message);
                }
            }
            if entry.run.status.active()
            {
                let status = if entry.run.status == StudyStatus::CancelRequested {StudyStatus::Cancelled} else {StudyStatus::Interrupted};
                entry.run.settle(status,"마지막 봉인 후보를 보존했습니다. 명시적으로 재개할 수 있습니다.".to_owned());
            }
        }
        self.publish_state(state)
    }

    fn run_one_sweep_candidate(&self, id: Uuid, entry: &mut SavedDesignSweep) -> Result<()>
    {
        let (definition,document) = self.design_sweep_baseline(id,entry)?;
        let spec = &definition["specification"];
        let budget = &spec["budget"];
        if definition["engine_identity"] != sweep_engine()
        {
            return Err(Error::Version("연구의 제어·계산 원문이 현재 엔진과 다릅니다."));
        }
        if entry.run.wall_seconds >= budget["wall_seconds"].as_f64().unwrap_or(0.)
        {
            return Err(Error::Resource("누적 실행 시간 예산을 소진했습니다."));
        }
        let ordinal = entry.run.records.len();
        let circuit = &definition["network"]["circuit"];
        let normalized = SweepInput::parse_circuit(spec,&document,circuit)?;
        if normalized.count != entry.count
        {
            return Err(Error::Integrity("봉인 연구의 후보 개수가 다릅니다."));
        }
        let (mut row,modified) = planned_circuit_row(&normalized,circuit,&document,&physical_model(&document)?,ordinal)?;
        row["study_id"] = json!(id);
        row["phase"] = json!("done");
        row["convergence_state"] = json!("not_established");
        row["physics_validated"] = json!(false);

        let folder = format!("{}/sweeps/{id}/candidates/{ordinal}",self.api_path()?);
        let mut files = BTreeMap::new();
        let mut outcome = SweepOutcome::Failed;
        if row["validation_status"] == "valid"
        {
            let dataset_ref = &definition["network"]["dataset"];
            let required = dataset_ref["bytes"].as_u64().unwrap_or(0).saturating_mul(4).saturating_add(32 * 1024 * 1024);
            if budget["ram_bytes"].as_u64().is_none_or(|ram| required > ram)
            {
                return Err(Error::Resource("후보의 초기 RAM 추정이 연구 예산을 초과했습니다."));
            }
            let cached = entry.run.records.iter().rev().find(|(_,record)| {
                record.outcome == SweepOutcome::Completed && record.evaluation_key == row["evaluation_key"]
            });
            let (dataset,diagnostics) = if let Some((&previous,_)) = cached
            {
                let prior = self.read_sweep_record(id,entry,previous)?.ok_or(Error::Integrity("재사용할 후보가 없습니다."))?;
                let data = read_result(self,id,&prior["results"]["dataset"])?;
                let mut diagnostics = read_result(self,id,&prior["results"]["diagnostics"])?["items"].as_array()
                    .ok_or(Error::Integrity("재사용할 후보 진단 목록이 없습니다."))?.clone();
                diagnostics.push(json!({"code":"I_REUSED","source_ordinal":previous,"original_candidate_preserved":true}));
                row["cached_from_ordinal"] = json!(previous);
                row["results"]["dataset"] = prior["results"]["dataset"].clone();
                (Some(data),diagnostics)
            }
            else
            {
                let original = read_json(self,dataset_ref)?;
                match calculate_sweep_network(&original,&modified)
                {
                    Ok((mut data,diagnostics)) =>
                    {
                        data["provenance"]["host_source"] = definition["calculation_source"].clone();
                        (Some(data),diagnostics)
                    }
                    Err(error @ (Error::Conflict(_) | Error::Unsupported(_) | Error::Geometry(_) | Error::Schema(_))) =>
                    {
                        let code = match &error
                        {
                            Error::Unsupported(_) => "E_UNSUPPORTED",
                            Error::Geometry(_) => "E_GEOMETRY",
                            Error::Schema(_) => "E_SCHEMA",
                            _ => "E_CONFLICT",
                        };
                        row["diagnostics"] = json!([diagnostic(code,&error.to_string())]);
                        outcome = if code == "E_UNSUPPORTED" {SweepOutcome::Skipped} else {SweepOutcome::Failed};
                        row["validation_status"] = json!(if outcome == SweepOutcome::Skipped {"unsupported"} else {"invalid"});
                        (None,Vec::new())
                    }
                    Err(error) => return Err(error),
                }
            };
            if let Some(data) = dataset
            {
                if row["results"]["dataset"].is_null()
                {
                    row["results"]["dataset"] = result_file(&mut files,&folder,"dataset",&data)?;
                }
                let assessments = assess_targets(&document,spec,&data)?;
                let evaluated = assessments.iter().any(|report| report["status"] != "not_evaluated");
                let assessments = json!({"schema":"rfad.sweep-assessments/0.1","assessments":assessments,
                    "continuous_band_verified":false,"physics_validated":false});
                row["results"]["assessment"] = result_file(&mut files,&folder,"assessment",&assessments)?;
                row["results"]["diagnostics"] = result_file(&mut files,&folder,"diagnostics",
                    &json!({"schema":"rfad.sweep-diagnostics/0.1","items":diagnostics}))?;
                row["state"] = json!("completed");
                row["outcome"] = json!(if evaluated {"evaluated"} else {"not_evaluated"});
                outcome = SweepOutcome::Completed;
            }
        }
        if outcome != SweepOutcome::Completed
        {
            row["state"] = json!(if outcome == SweepOutcome::Skipped {"skipped"} else {"failed"});
            let geometry = row["diagnostics"].as_array().is_some_and(|items| items.iter().any(|item| item["code"] == "E_GEOMETRY"));
            row["outcome"] = json!(if outcome == SweepOutcome::Skipped {"unsupported"} else if geometry {"invalid_geometry"} else {"invalid_input"});
        }
        let artifact = result_file(&mut files,&folder,"record",&row)?;
        let bytes: u64 = files.values().map(|raw| raw.len() as u64).sum();
        if budget["disk_bytes"].as_u64().is_none_or(|disk| entry.disk_bytes.saturating_add(entry.run.bytes).saturating_add(bytes) > disk)
        {
            return Err(Error::Resource("후보 결과의 보존 비용이 연구 디스크 예산을 초과했습니다."));
        }
        for (path,raw) in &files
        {
            self.seal_project_source(path,raw)?;
        }
        entry.run.bytes += bytes;
        entry.run.records.insert(ordinal,SweepRecord {outcome,evaluation_key:row["evaluation_key"].clone(),artifact});
        entry.run.status = StudyStatus::Running;
        entry.run.message = Some("후보 계산과 표본 평가를 보존했습니다.".to_owned());
        Ok(())
    }

    pub(super) fn read_sweep_record(&self, id: Uuid, entry: &SavedDesignSweep, index: usize) -> Result<Option<Value>>
    {
        let Some(record) = entry.run.records.get(&index) else
        {
            return Ok(None);
        };
        let prefix = format!("{}/sweeps/{id}/candidates/{index}/record-",self.api_path()?);
        if record.artifact["uri"].as_str().is_none_or(|uri| !uri.starts_with(&prefix))
        {
            return Err(Error::Integrity("후보 기록의 소유 경로가 다릅니다."));
        }
        let candidate = read_json(self,&record.artifact)?;
        if candidate["study_id"] != json!(id) || candidate["ordinal"] != index || candidate["evaluation_key"] != record.evaluation_key
            || candidate["state"] != json!(record.outcome)
        {
            return Err(Error::Integrity("후보 기록의 식별자 또는 원래 판정이 다릅니다."));
        }
        Ok(Some(candidate))
    }

    fn verify_sweep_records(&self, id: Uuid, entry: &SavedDesignSweep) -> Result<()>
    {
        for index in 0..entry.run.records.len()
        {
            let row = self.read_sweep_record(id,entry,index)?.ok_or(Error::Integrity("후보의 순번이 이어지지 않습니다."))?;
            if row["state"] == "completed"
            {
                for key in ["dataset","assessment","diagnostics"]
                {
                    read_result(self,id,&row["results"][key])?;
                }
            }
            if let Some(plan) = row.get("analysis_plan")
            {
                let plan = self.read_solver_artifact(plan)?;
                let snapshot = &plan["snapshot"];
                if entry.kind == SweepKind::GridSweep
                {
                    if snapshot["grid_candidate"] != json!({"study_id":id,"ordinal":index})
                        || self.frozen_grid_source(snapshot)? != plan["source_semantics"]
                    {
                        return Err(Error::Integrity("종료한 설계 후보 계획의 파생 원문이 다릅니다."));
                    }
                }
                else if *snapshot != entry.snapshot
                {
                    return Err(Error::Integrity("종료한 수치 후보 계획의 봉인 기준이 다릅니다."));
                }
            }
        }
        Ok(())
    }
}

pub(super) fn read_result(project: &Project, id: Uuid, reference: &Value) -> Result<Value>
{
    let prefix = format!("{}/sweeps/{id}/candidates/",project.api_path()?);
    if reference["uri"].as_str().is_none_or(|uri| !uri.starts_with(&prefix))
    {
        return Err(Error::Integrity("스윕 결과의 소유 경로가 다릅니다."));
    }
    read_json(project,reference)
}

fn read_json(project: &Project, reference: &Value) -> Result<Value>
{
    let raw = project.read_artifact_reference(reference,CANDIDATE_BYTES)?;
    let value = serde_json::from_slice(&raw).map_err(|_| Error::Integrity("봉인 후보 또는 결과의 JSON이 다릅니다."))?;
    if canonical_bytes(&value)? != raw
    {
        return Err(Error::Integrity("봉인 후보 또는 결과의 정규 바이트가 다릅니다."));
    }
    Ok(value)
}

pub(super) fn result_file(files: &mut BTreeMap<String,Vec<u8>>, folder: &str, name: &str, value: &Value) -> Result<Value>
{
    let raw = canonical_bytes(value)?;
    if raw.len() as u64 > CANDIDATE_BYTES
    {
        return Err(Error::Resource("스윕 후보 또는 결과가 8 MiB를 초과했습니다."));
    }
    let path = format!("{folder}/{name}-{}.json",sha256(&raw));
    let artifact = reference(&path,&raw);
    files.insert(path,raw);
    Ok(artifact)
}

fn resumable(status: StudyStatus) -> bool
{
    matches!(status,StudyStatus::Cancelled | StudyStatus::Interrupted | StudyStatus::Failed | StudyStatus::Blocked)
}

pub(super) fn diagnostic(code: &str, message: &str) -> Value
{
    json!({"code":code,"severity":"blocking","message_ko":message,"entity_ids":[],"field_paths":[],"details":{},
        "suggested_actions":["현재 상태와 오류 원인을 확인한 후 다시 요청하십시오."],"recoverable":true})
}

pub(super) fn assess_targets(document: &Value, specification: &Value, dataset: &Value) -> Result<Vec<Value>>
{
    let page = NetworkPage::decode(dataset)?;
    let hash = canonical_hash(dataset)?;
    let targets = document["targets"].as_array().ok_or(Error::Integrity("스윕 목표 원문의 목록이 없습니다."))?;
    specification["target_ids"].as_array().into_iter().flatten().map(|id| {
        let original = targets.iter().find(|row| row["id"] == *id).ok_or(Error::Integrity("스윕이 고정한 목표가 없습니다."))?;
        let context = specification["target_contexts"].as_array().into_iter().flatten()
            .find(|row| row["target_id"] == *id).map(|row| &row["context"]);
        let mut missing = json!({"target_id":id,"target_revision_id":original["revision_id"],"status":"not_evaluated",
            "criteria":[],"continuous_band_verified":false,"physics_validated":false});
        let mut assessment = if let Some(context) = context
        {
            let target = resolve_target(document,original)?;
            match page.assess_target(dataset,&target,context,&Value::Null)
            {
                Ok(assessment) => assessment,
                Err(error) =>
                {
                    missing["diagnostic"] = diagnostic("E_CONFLICT",&error.to_string());
                    missing
                }
            }
        }
        else
        {
            missing["reason"] = json!("목표와 자료의 명시 포트/기준면 대응이 없습니다.");
            missing
        };
        assessment["evidence"] = json!({"target_original":original,"project_revision":document["revision_id"],
            "context":context,"dataset_hash":hash});
        Ok(assessment)
    }).collect()
}

fn resolve_target(document: &Value, target: &Value) -> Result<Value>
{
    let mut target = target.clone();
    resolve_quantity(document,&mut target["reference_impedance"])?;
    for key in ["start","end","reference"]
    {
        if let Some(value) = target["band"].get_mut(key)
        {
            resolve_quantity(document,value)?;
        }
    }
    if let Some(list) = target["band"]["sampling"]["frequencies"].as_array_mut()
    {
        for frequency in list
        {
            resolve_quantity(document,frequency)?;
        }
    }
    Ok(target)
}

fn resolve_quantity(document: &Value, value: &mut Value) -> Result<()>
{
    if let Some(id) = value["parameter_id"].as_str()
    {
        *value = document["parameters"][id].get("quantity").ok_or(Error::Integrity("스윕 목표에 수량 매개변수가 없습니다."))?.clone();
    }
    Ok(())
}
