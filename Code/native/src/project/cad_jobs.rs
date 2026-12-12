//! @brief 공개 OCCT 작업의 실행, 사용자 취소 및 검증한 산출물 게시를 관리한다.

use super::*;
use crate::archive::original_snapshot;
use crate::cadrun::{ap242_schema, step_preview, validate_cad_projection};
use crate::jobs::CadPurpose;
use crate::mesh::CAD_PROFILE;

mod reception;

#[cfg(test)]
mod lifecycle;

impl Project
{
    /// @brief 실제 봉인 파일의 원본을 확인하고 공개 CAD 입력의 경계를 검증한다.
    pub(crate) fn cad_snapshot(&self, id: Uuid, content_hash: &str, purpose: CadPurpose) -> Result<Value>
    {
        let snapshot = self.frozen_snapshot(id, content_hash)?;
        validate_cad_projection(&self.frozen_source(&snapshot)?, &snapshot,purpose)?;
        Ok(snapshot)
    }

    /// @brief 발행에 필요한 원본과 포함 범위를 작업자 없이 검토한다.
    pub(crate) fn cad_preview(&self, id: Uuid, content_hash: &str, runtime_configured: bool) -> Result<Value>
    {
        let snapshot = self.frozen_snapshot(id,content_hash)?;
        step_preview(&self.frozen_source(&snapshot)?,&snapshot,runtime_configured)
    }

    pub(crate) fn frozen_snapshot(&self, id: Uuid, content_hash: &str) -> Result<Value>
    {
        let snapshot = self.registered_snapshot(id)?.ok_or(Error::Integrity("등록된 불변 스냅샷이 없습니다."))?;
        if snapshot["content_hash"] != content_hash
        {
            return Err(Error::Integrity("요청한 스냅샷의 내용 해시가 다릅니다."));
        }
        Ok(snapshot)
    }

    pub(super) fn registered_snapshot(&self, id: Uuid) -> Result<Option<Value>>
    {
        let snapshot = match self.snapshots().find(|snapshot| snapshot["snapshot_id"] == json!(id))
        {
            Some(snapshot) => Some(snapshot.clone()),
            None => original_snapshot(&self.root, id)?,
        };
        let Some(mut snapshot) = snapshot else
        {
            return Ok(None);
        };
        if let Some(relative) = snapshot["artifact"]["uri"].as_str().filter(|uri| !uri.starts_with("projects/"))
        {
            snapshot["artifact"]["uri"] = json!(format!("{}/{relative}", self.api_path()?));
        }
        Ok(Some(snapshot))
    }

    pub(crate) fn has_cad_work(&self) -> bool
    {
        self.state.jobs.values().any(|job| job.operation.uses_cad_worker()
            && matches!(job.state(), "queued" | "running" | "cancel_requested"))
    }

    /// @brief 이미 실행 중인 작업의 종료를 조사하거나 새 OCCT 자식을 시작한다.
    pub(crate) fn tick_cad(&mut self, executable: Option<&Path>, now: i64) -> Result<()>
    {
        if let Some((key, mut task)) = self.active_cad.take()
        {
            if self.state.jobs[&key].state() == "cancel_requested"
            {
                let pid = task.pid();
                let terminated = task.stop()?;
                return self.finish_cad(key, "cancelled", now, json!({
                    "native_process_id":pid,"process_reaped":true,"termination_requested":terminated,"native_reap_ms":task.reap_ms(),
                }));
            }
            return match task.ready()
            {
                Ok(false) =>
                {
                    self.active_cad = Some((key, task));
                    Ok(())
                }
                Ok(true) =>
                {
                    let job = &self.state.jobs[&key];
                    let purpose = match job.operation
                    {
                        Operation::Cad { purpose, .. } => purpose,
                        _ => CadPurpose::Step,
                    };
                    let result = task.publish(&self.root, &self.api_path()?, purpose).and_then(|manifest| self.cad_outcome(job, &manifest));
                    self.finish_cad_result(key, now, result)
                }
                Err(error) => self.finish_cad_result(key, now, Err(error)),
            };
        }
        let Some((key, job)) = self.state.jobs.iter().filter(|(_, job)| job.operation.uses_cad_worker()
            && matches!(job.state(), "queued" | "running" | "cancel_requested")).min_by_key(|(_, job)| job.accepted_at) else
        {
            return Ok(());
        };
        let key = *key;
        let job = job.clone();
        if job.state() != "queued"
        {
            if self.recover_published_cad(key, now)?
            {
                return Ok(());
            }
            return self.finish_cad(key, "interrupted", now, json!("이전 연결의 CAD 작업이 완료되기 전에 종료됐습니다."));
        }
        let result = self.start_cad(executable, &job);
        match result
        {
            Ok(task) =>
            {
                let pid = task.pid();
                let mut state = self.state.clone();
                state.jobs.get_mut(&key).expect("접수한 CAD 작업이 필요합니다.")
                    .add_event("running", now, Some(("process_id", json!(pid))));
                self.publish_state(state)?;
                self.active_cad = Some((key, task));
                Ok(())
            }
            Err(error) => self.finish_cad_result(key, now, Err(error)),
        }
    }

    /// @brief 파일 게시 후 호스트가 종료된 경우 매니페스트를 검증해 원래 작업의 마지막 상태를 복구한다.
    pub(super) fn recover_published_cad(&mut self, key: Uuid, now: i64) -> Result<bool>
    {
        let job = self.state.jobs.get(&key).ok_or(Error::Integrity("복구할 CAD 작업을 찾을 수 없습니다."))?;
        if !job.operation.uses_cad_worker() || job.state() != "running"
        {
            return Ok(false);
        }
        let manifest = self.root.join(format!("{}/artifacts/{}/manifest.json", self.api_path()?, job.run_id));
        if !manifest.is_file()
        {
            return Ok(false);
        }
        let result = self.cad_outcome(job, &manifest);
        self.finish_cad_result(key, now, result)?;
        Ok(true)
    }

    pub(crate) fn stop_cad(&mut self, now: i64) -> Result<()>
    {
        if let Some((key, mut task)) = self.active_cad.take()
        {
            let pid = task.pid();
            let started = Instant::now();
            let terminated = task.stop()?;
            let elapsed = task.reap_ms().unwrap_or_else(|| started.elapsed().as_secs_f64() * 1000.);
            let status = if self.state.jobs[&key].state() == "cancel_requested"
            {
                "cancelled"
            }
            else
            {
                "interrupted"
            };
            self.finish_cad(key, status, now, json!({
                "native_process_id":pid,"process_reaped":true,"termination_requested":terminated,
                "native_reap_ms":elapsed
            }))?;
        }
        Ok(())
    }

    pub(crate) fn latest_cad(&self) -> Value
    {
        let chosen = self.state.latest_cad_job.and_then(|id| self.state.jobs.values().find(|job| job.id == id));
        let result = chosen.and_then(|job| job.events.last()).and_then(|event| event.get("operation_result"));
        let mut response = json!({"profile":"rfad.cad-view/0.1","job_id":chosen.map(|job| job.id),"result":result});
        if result.is_some_and(|result| result["projection_purpose"] == "step")
            && let Some(view) = self.state.latest_geometry_job.and_then(|id| self.state.jobs.values().find(|job| job.id == id))
                .and_then(|job| job.events.last()).and_then(|event| event.get("operation_result"))
        {
            response["view_result"] = view.clone();
        }
        response
    }

    pub(crate) fn frozen_source(&self, snapshot: &Value) -> Result<Value>
    {
        if snapshot.get("grid_candidate").is_some()
        {
            return self.frozen_grid_source(snapshot);
        }
        let id: Uuid = serde_json::from_value(snapshot["snapshot_id"].clone())?;
        let revision: Uuid = serde_json::from_value(snapshot["revision_id"].clone())?;
        let reference = self.revision(revision)?;
        if snapshot["project_id"] != json!(self.id()) || snapshot["artifact"]["sha256"] != reference.sha256
            || snapshot["artifact"]["bytes"] != reference.bytes
        {
            return Err(Error::Integrity("스냅샷과 원본 개정의 소유자 또는 파일 해시가 다릅니다."));
        }
        let path = self.root.join(format!("snapshots/{revision}/{id}/project.json")).canonicalize()?;
        if !path.starts_with(&self.root)
        {
            return Err(Error::Integrity("스냅샷 파일이 프로젝트 경로를 벗어났습니다."));
        }
        let raw = read_limited(&path, reference.bytes)?;
        let document = self.read_revision(revision)?;
        if canonical_bytes(&document)? != raw || snapshot["content_hash"] != canonical_hash(&document)?
            || snapshot["schema_version"] != document["schema_version"]
        {
            return Err(Error::Integrity("스냅샷을 만들 때 봉인한 원본 바이트가 다릅니다."));
        }
        Ok(document)
    }

    fn start_cad(&self, executable: Option<&Path>, job: &Job) -> Result<CadTask>
    {
        let executable = executable.ok_or(Error::Unsupported("공개 CAD 작업에 OCCT 작업자를 연결하십시오."))?;
        match &job.operation
        {
            Operation::Cad {snapshot,worker_sha256,purpose} =>
                CadTask::launch(&self.root,executable,snapshot.clone(),self.frozen_source(snapshot)?,job.run_id,Some(worker_sha256),*purpose),
            Operation::CadVerify {original_job_id,manifest_sha256,worker_sha256} =>
                CadTask::verify(&self.root,executable,self.step_source(*original_job_id,manifest_sha256)?,job.run_id,worker_sha256),
            _ => Err(Error::Integrity("CAD 작업의 입력 종류가 올바르지 않습니다.")),
        }
    }

    fn cad_outcome(&self, job: &Job, path: &Path) -> Result<Value>
    {
        if let Operation::CadVerify {original_job_id,manifest_sha256,worker_sha256} = &job.operation
        {
            return self.reception_outcome(job.run_id,*original_job_id,manifest_sha256,worker_sha256,path);
        }
        let Operation::Cad { snapshot, worker_sha256, purpose } = &job.operation else
        {
            return Err(Error::Integrity("CAD 게시 작업의 입력 종류가 올바르지 않습니다."));
        };
        let run = job.run_id;
        let raw = read_limited(path, 1024 * 1024)?;
        let manifest: Value = serde_json::from_slice(&raw)?;
        let mesh = self.read_cad_mesh(path)?;
        if mesh.run_id != run || manifest["snapshot"] != *snapshot || manifest["runtime"]["worker_sha256"] != worker_sha256.as_str()
            || manifest["projection_purpose"].as_str().unwrap_or("geometry") != purpose.as_str()
        {
            return Err(Error::Integrity("게시한 CAD 출력의 실행, 고정 스냅샷 또는 작업자 해시가 다릅니다."));
        }
        let mut artifacts = manifest["artifacts"].as_array().cloned()
            .ok_or(Error::Integrity("게시한 CAD 출력 파일 목록이 없습니다."))?;
        let mut schema = None;
        let mut validation = None;
        for artifact in &artifacts
        {
            let bytes = self.read_artifact_reference(artifact, 64 * 1024 * 1024)?;
            match artifact["role"].as_str()
            {
                Some("step") => schema = ap242_schema(&bytes).map(str::to_owned),
                Some("validation") => validation = Some(serde_json::from_slice::<Value>(&bytes)?),
                _ => (),
            }
        }
        let schema = schema.ok_or(Error::Integrity("게시한 STEP 헤더에서 AP242 스키마를 확인하지 못했습니다."))?;
        let validation = validation.ok_or(Error::Integrity("게시한 OCCT 재수신 검증 자료가 없습니다."))?;
        let solid_count = validation["bodies"].as_array().ok_or(Error::Integrity("검증 자료에 CAD 몸체가 없습니다."))?
            .iter().try_fold(0u64, |sum, body| {
                body["solid_count"].as_u64().and_then(|count| sum.checked_add(count))
                    .ok_or(Error::Integrity("CAD 몸체의 검증 솔리드 수가 올바르지 않습니다."))
            })?;
        let uri = format!("{}/artifacts/{run}/manifest.json", self.api_path()?);
        artifacts.push(json!({
            "artifact_id":Uuid::new_v5(&run, b"manifest"),"uri":uri,"bytes":raw.len(),"sha256":sha256(&raw),
            "producer":"tracewave-cad-worker","role":"manifest","media_type":"application/json","run_id":run,
            "snapshot_id":manifest["snapshot"]["snapshot_id"],"status":"generated_unverified","profile_id":CAD_PROFILE,
        }));
        let mut result = json!({
            "snapshot":manifest["snapshot"],"profile":CAD_PROFILE,"status":"generated_unverified","artifacts":artifacts,
            "step_schema":schema,"body_count":mesh.bodies.len(),"solid_count":solid_count,"projection_purpose":purpose.as_str(),
            "kernel_independent":false,"physics_verified":false,"manufacturing_verified":false,
        });
        if let Some(placement) = validation.get("environment_placement")
        {
            result["environment_placement"] = placement.clone();
        }
        Ok(result)
    }

    fn finish_cad_result(&mut self, key: Uuid, now: i64, result: Result<Value>) -> Result<()>
    {
        match result
        {
            Ok(result) => self.finish_cad(key, "completed", now, result),
            Err(error) => self.finish_cad(key, "failed", now, json!({
                "code":error.to_string().split_whitespace().next().unwrap_or("E_DISK"),"message_ko":error.to_string(),
            })),
        }
    }

    fn finish_cad(&mut self, key: Uuid, status: &str, now: i64, result: Value) -> Result<()>
    {
        let mut state = self.state.clone();
        let name = match status
        {
            "completed" => "operation_result",
            "failed" => "error",
            _ => "native_process",
        };
        let job = state.jobs.get_mut(&key).expect("접수한 CAD 작업이 필요합니다.");
        let reap_ms = result["native_reap_ms"].as_f64();
        let confirmed = result["process_reaped"] == true;
        job.add_event(status, now, Some((name, result)));
        if matches!(status, "cancelled" | "interrupted") && confirmed
        {
            let event = job.events.last_mut().expect("취소 종료 이벤트가 필요합니다.");
            event["termination_confirmed"] = json!(true);
            if let Some(elapsed) = reap_ms
            {
                event["native_reap_ms"] = json!(elapsed);
            }
        }
        if status == "completed" && matches!(job.operation,Operation::Cad { .. })
        {
            if matches!(job.operation, Operation::Cad { purpose:CadPurpose::Geometry, .. })
            {
                state.latest_geometry_job = Some(job.id);
            }
            else if state.latest_geometry_job.is_none()
            {
                state.latest_geometry_job = state.latest_cad_job.filter(|id| self.state.jobs.values().any(|prior| {
                    prior.id == *id && matches!(prior.operation, Operation::Cad { purpose:CadPurpose::Geometry, .. })
                }));
            }
            state.latest_cad_job = Some(job.id);
        }
        self.publish_state(state)
    }
}
