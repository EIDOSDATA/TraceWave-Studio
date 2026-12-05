//! @brief 격자 연구의 준비·실행을 단일 네이티브 슬롯에서 진행하고 중단을 보존한다.

use super::*;

const MAX_ATTEMPTS: usize = 24;
const STOP_MESSAGE: &str = "연구의 현재 작업을 중지합니다.";

#[derive(Clone, Copy, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::project) enum StudyStatus
{
    #[default]
    Ready,
    Running,
    Resuming,
    CancelRequested,
    Cancelled,
    Interrupted,
    Failed,
    Blocked,
    Completed,
}

impl StudyStatus
{
    pub(in crate::project) fn active(self) -> bool
    {
        matches!(self,Self::Running | Self::Resuming | Self::CancelRequested)
    }
}

pub(crate) struct StudyControl<'a>
{
    pub method: &'a str,
    pub id: Uuid,
    pub epoch: Uuid,
    pub key: &'a str,
    pub digest: String,
}

impl Project
{
    pub(crate) fn has_study_work(&self) -> bool
    {
        self.state.studies.values().any(|study| study.state.active())
    }

    /// @brief 원래 연구를 같은 실행기에서 시작하거나, 명시적으로 재개하거나, 실제 작업을 취소한다.
    pub(crate) fn control_study(&mut self, request: StudyControl<'_>, executable: Option<&Path>, other_slot_busy: bool,
        now: i64) -> Result<Value>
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
        let study = self.state.studies.get(&request.id).ok_or(Error::Schema("현재 프로젝트의 연구를 찾을 수 없습니다."))?;
        let mut owner_to_cancel = None;
        let mut updated = self.state.clone();
        let entry = updated.studies.get_mut(&request.id).expect("등록된 연구가 필요합니다.");
        match request.method
        {
            "study.cancel" =>
            {
                if study.state.active()
                {
                    entry.state = StudyStatus::CancelRequested;
                    entry.message = Some(STOP_MESSAGE.to_owned());
                    if let Some(owner) = study.current_job
                    {
                        let job = updated.jobs.get_mut(&owner).ok_or(Error::Integrity("현재 연구의 접수 작업이 없습니다."))?;
                        if job.operation.uses_native_worker() && matches!(job.state(),"preparing" | "running" | "postprocessing")
                        {
                            job.add_event("cancel_requested",now,Some(("reason",json!(STOP_MESSAGE))));
                            owner_to_cancel = Some(owner);
                        }
                        else if job.state() == "queued"
                        {
                            job.cancel_queued(STOP_MESSAGE,now);
                        }
                    }
                    else
                    {
                        entry.state = StudyStatus::Cancelled;
                    }
                }
            }
            "study.start" | "study.resume" =>
            {
                let is_start = request.method == "study.start";
                let permitted = if is_start {study.state == StudyStatus::Ready} else {
                    matches!(study.state,StudyStatus::Cancelled | StudyStatus::Interrupted | StudyStatus::Failed | StudyStatus::Blocked)
                };
                if !permitted
                {
                    return Err(Error::Conflict("현재 연구 상태에서는 실행 또는 재개할 수 없습니다."));
                }
                if self.has_study_work() || self.has_solver_work() || self.has_design_sweep_work() || other_slot_busy
                {
                    return Err(Error::Resource("다른 연구 또는 해석이 openEMS 작업 슬롯을 사용하고 있습니다."));
                }
                validate_runtime(executable,&study.runtime_identity)?;
                self.verify_study_definition(study)?;
                for case in &study.cases
                {
                    let plan = self.verify_study_case(study,case)?;
                    if let Some(prepared) = &case.prepared_plan
                    {
                        self.verify_study_preparation(prepared,case_budget(&plan)?,executable)?;
                    }
                    if case.result_id.is_none() && case.attempts.len() >= MAX_ATTEMPTS
                    {
                        return Err(Error::Resource("연구 사례의 24개 시도 상한에 도달했습니다."));
                    }
                }
                entry.state = if is_start {StudyStatus::Running} else {StudyStatus::Resuming};
                entry.message = Some("원래 설정과 완료한 준비·결과를 보존하여 진행합니다.".to_owned());
            }
            _ => return Err(Error::Schema("지원하지 않는 연구 제어입니다.")),
        }
        let response = json!({"study_id":request.id,"state":entry.state});
        updated.study_receipts.insert(key,ResponseReceipt {digest:request.digest,expires_at:now + RETENTION_SECONDS,response:response.clone()});
        self.publish_state(updated)?;
        if let (Some(owner),Some((active,task))) = (owner_to_cancel,&mut self.active_solver)
            && owner == *active
        {
            task.request_cancel(Instant::now());
        }
        Ok(response)
    }

    /// @brief 앞 단계의 게시가 끝났을 때만 다음 후보의 준비 또는 실제 해석을 접수한다.
    pub(crate) fn tick_study(&mut self, executable: Option<&Path>, now: i64) -> Result<()>
    {
        let Some(study) = self.state.studies.values().find(|study| study.state.active()).cloned() else
        {
            return Ok(());
        };
        let mut updated = self.state.clone();
        let entry = updated.studies.get_mut(&study.id).expect("등록된 연구가 필요합니다.");
        if let Some(owner) = entry.current_job
        {
            let job = updated.jobs.get(&owner).ok_or(Error::Integrity("등록된 연구 작업을 찾을 수 없습니다."))?;
            if absorb_job(entry,job)?
            {
                self.publish_state(updated)?;
            }
            return Ok(());
        }
        if entry.state == StudyStatus::CancelRequested
        {
            entry.state = StudyStatus::Cancelled;
            entry.message = Some("해석 작업의 종료를 확인했습니다.".to_owned());
        }
        else if let Some(index) = study.cases.iter().position(|case| case.result_id.is_none())
        {
            if self.has_solver_work()
            {
                return Ok(());
            }
            let case = &study.cases[index];
            let admission = self.admit_study_case(&study,case,executable,now);
            match admission
            {
                Ok(job) =>
                {
                    let owner = Uuid::new_v4();
                    entry.cases[index].attempts.push(owner);
                    entry.current_job = Some(owner);
                    entry.state = StudyStatus::Running;
                    entry.message = Some(if case.prepared_plan.is_some() {"격자 후보를 해석합니다."} else {"격자 후보의 입력을 봉인합니다."}.to_owned());
                    updated.jobs.insert(owner,job);
                }
                Err(error) =>
                {
                    entry.state = StudyStatus::Blocked;
                    entry.message = Some(error.to_string());
                }
            }
        }
        else if study.specification["field_adaptive"].is_object()
        {
            if let Err(error) = self.advance_field_study(&study,entry,executable)
            {
                entry.state = StudyStatus::Blocked;
                entry.message = Some(error.to_string());
            }
        }
        else
        {
            match self.seal_study_assessment(&study)
            {
                Ok(assessment) =>
                {
                    entry.assessment = Some(assessment);
                    entry.state = StudyStatus::Completed;
                    entry.message = Some("모든 격자 후보의 해석 결과와 단일 축 판정을 봉인했습니다.".to_owned());
                }
                Err(error) =>
                {
                    entry.state = StudyStatus::Blocked;
                    entry.message = Some(error.to_string());
                }
            }
        }
        self.publish_state(updated)
    }

    fn admit_study_case(&self, study: &Study, case: &StudyCase, executable: Option<&Path>, now: i64) -> Result<Job>
    {
        if self.state.jobs.len() >= MAX_JOBS || self.receipt_count() >= MAX_RECEIPTS || case.attempts.len() >= MAX_ATTEMPTS
        {
            return Err(Error::Resource("연구 사례 또는 작업 보존 상한에 도달했습니다."));
        }
        validate_runtime(executable,&study.runtime_identity)?;
        self.verify_study_definition(study)?;
        let plan = self.verify_study_case(study,case)?;
        let budget = case_budget(&plan)?;
        let operation = if let Some(reference) = &case.prepared_plan
        {
            Operation::SolverRun {prepared_plan:reference.clone(),budget_seconds:budget,raw_result_id:None}
        }
        else
        {
            Operation::SolverPrepare {analysis_plan:case.analysis_plan.clone(),prepared_id:Uuid::new_v4(),budget_seconds:budget}
        };
        let hash = canonical_hash(&json!([study.id,case.analysis_plan["plan_id"],case.attempts.len()]))?;
        let revision = serde_json::from_value(study.snapshot["revision_id"].clone())?;
        Ok(Job::accept(hash,Some(revision),operation,now))
    }

    /// @brief 재열기 또는 정상 종료에서 원래 작업을 중단 상태로 기록하고 자동 재개를 막는다.
    pub(crate) fn park_studies(&mut self, now: i64) -> Result<()>
    {
        if !self.has_study_work()
        {
            return Ok(());
        }
        let publications: Vec<_> = self.state.studies.values().filter(|study| study.state.active())
            .filter_map(|study| study.current_job).collect();
        for owner in publications
        {
            self.recover_published_solver(owner,now)?;
        }
        let mut updated = self.state.clone();
        for study in updated.studies.values_mut().filter(|study| study.state.active())
        {
            if let Some(owner) = study.current_job
            {
                let job = updated.jobs.get_mut(&owner).ok_or(Error::Integrity("중단한 연구의 접수 작업이 없습니다."))?;
                if matches!(job.state(),"queued" | "preparing" | "running" | "postprocessing" | "cancel_requested")
                {
                    let state = if study.state == StudyStatus::CancelRequested {"cancelled"} else {"interrupted"};
                    job.add_event(state,now,Some(("reason",json!("연구 서비스를 종료하거나 다시 열었습니다."))));
                }
                absorb_job(study,job)?;
            }
            if study.state.active()
            {
                study.state = if study.state == StudyStatus::CancelRequested {StudyStatus::Cancelled} else {StudyStatus::Interrupted};
                study.message = Some("마지막 완료 단계까지 보존했습니다. 명시적으로 재개할 수 있습니다.".to_owned());
            }
        }
        self.publish_state(updated)
    }
}

fn validate_runtime(executable: Option<&Path>, runtime: &Value) -> Result<()>
{
    let engine = executable.ok_or(Error::Version("연구를 봉인한 네이티브 openEMS가 필요합니다."))?;
    if runtime["engine_sha256"] != solver_digest(engine)?
    {
        return Err(Error::Version("연구를 봉인한 네이티브 openEMS와 현재 실행 파일이 다릅니다."));
    }
    verify_transform(engine,runtime)
}

fn case_budget(plan: &Value) -> Result<f64>
{
    plan["resource_estimate"]["max_wall_time_seconds"].as_f64().filter(|value| value.is_finite() && *value > 0.)
        .ok_or(Error::Integrity("봉인한 연구 계획의 시간 제한이 없습니다."))
}

fn absorb_job(study: &mut Study, job: &Job) -> Result<bool>
{
    let terminal = match job.state()
    {
        "completed" =>
        {
            let case = study.cases.iter_mut().find(|case| case.result_id.is_none())
                .ok_or(Error::Integrity("완료 작업에 대응할 연구 후보가 없습니다."))?;
            let result = &job.events.last().ok_or(Error::Integrity("연구 작업에 게시 결과가 없습니다."))?["operation_result"];
            match &job.operation
            {
                Operation::SolverPrepare {analysis_plan,..} if *analysis_plan == case.analysis_plan && result["prepared_plan"].is_object() =>
                {
                    case.prepared_plan = Some(result["prepared_plan"].clone());
                }
                Operation::SolverRun {prepared_plan,..} if Some(prepared_plan) == case.prepared_plan.as_ref() && result["artifact_id"] == json!(job.run_id) =>
                {
                    case.result_id = Some(job.run_id);
                }
                _ => return Err(Error::Integrity("완료한 작업이 원래 연구 계획 또는 준비와 다릅니다.")),
            }
            None
        }
        "failed" => Some(StudyStatus::Failed),
        "cancelled" => Some(StudyStatus::Cancelled),
        "interrupted" => Some(StudyStatus::Interrupted),
        _ => return Ok(false),
    };
    study.current_job = None;
    if study.state == StudyStatus::CancelRequested
    {
        study.state = StudyStatus::Cancelled;
        study.message = Some("해석 작업의 종료를 확인했습니다.".to_owned());
    }
    else if let Some(state) = terminal
    {
        study.state = state;
        study.message = Some(job.events.last().and_then(|event| event["error"]["message_ko"].as_str())
            .unwrap_or("작업 종료를 기록했습니다. 이전 준비 및 완료 자료를 보존합니다.").to_owned());
    }
    Ok(true)
}
