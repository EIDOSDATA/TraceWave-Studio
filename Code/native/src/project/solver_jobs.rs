//! @brief 공개 해석 계획과 준비 결과의 불변 참조를 기록한다.

use super::*;
use crate::solver::{NATIVE_PCB_PROFILE, NATIVE_REFERENCE_PROFILE, SolverInputs, SolverMode, make_native_plan,
    make_public_pcb_plan, make_reference_plan, prepare_native_plan, solver_digest, verify_transform};
use std::time::Duration;

/// @brief 공개 작업과 데스크톱 준비의 저장 PCB 설정을 같은 네이티브 계획으로 바꾼다.
pub(super) fn public_pcb_plan(snapshot: Value, source: Value, settings: Value, executable: &Path) -> Result<Value>
{
    let native = super::solver_preview::native_settings(&source, &settings)?;
    make_public_pcb_plan(snapshot, source, native, &settings, executable)
}

impl Project
{
    /// @brief 등록한 스냅샷에서 지정한 PCB 또는 고정 PEC 분석 계획을 생성한다.
    pub(crate) fn solver_plan(&self, snapshot_id: Uuid, hash: &str, profile: &str, settings: Value,
        executable: &Path) -> Result<Operation>
    {
        let snapshot = self.frozen_snapshot(snapshot_id, hash)?;
        let source = self.frozen_source(&snapshot)?;
        let plan = match profile
        {
            NATIVE_PCB_PROFILE => make_native_plan(snapshot, source, settings, executable)?,
            "rfad.openems.pcb-single-port/0.1" | "rfad.openems.pcb-multiport/0.1" =>
            {
                let count = source["ports"].as_array().map_or(0, Vec::len);
                if (profile == "rfad.openems.pcb-single-port/0.1" && count != 1)
                    || (profile == "rfad.openems.pcb-multiport/0.1" && count < 2)
                {
                    return Err(Error::Schema("공개 해석 프로파일과 실제 급전 수가 다릅니다."));
                }
                public_pcb_plan(snapshot, source, settings, executable)?
            }
            NATIVE_REFERENCE_PROFILE => make_reference_plan(snapshot, source, settings, executable)?,
            _ => return Err(Error::Unsupported("네이티브 분석 프로파일을 지원하지 않습니다.")),
        };
        Ok(Operation::SolverPlan {plan})
    }

    pub(crate) fn solver_prepare(&self, plan_id: Uuid, hash: &str, budget: f64, executable: &Path) -> Result<Operation>
    {
        let reference = self.state.jobs.values().filter(|job| job.state() == "completed"
            && matches!(job.operation, Operation::SolverPlan { .. }))
            .filter_map(|job| job.events.last().map(|event| &event["operation_result"]["analysis_plan"]))
            .find(|reference| reference["plan_id"] == json!(plan_id))
            .ok_or(Error::Integrity("이 프로젝트에 등록된 분석 계획 참조가 없습니다."))?;
        if reference["content_hash"] != hash
        {
            return Err(Error::Integrity("요청한 분석 계획의 내용 해시가 다릅니다."));
        }
        let plan = self.read_solver_artifact(reference)?;
        if plan["runtime_identity"]["engine_sha256"] != solver_digest(executable)?
        {
            return Err(Error::Version("네이티브 실행 파일이 분석 계획에 기록한 파일과 다릅니다."));
        }
        verify_transform(executable, &plan["runtime_identity"])?;
        if !budget.is_finite() || budget <= 0.0 || budget > plan["resource_estimate"]["max_wall_time_seconds"].as_f64().unwrap_or_default()
        {
            return Err(Error::Resource("준비 시간 제한이 분석 계획의 실행 예산을 벗어납니다."));
        }
        Ok(Operation::SolverPrepare { analysis_plan:reference.clone(), prepared_id:Uuid::new_v4(), budget_seconds:budget })
    }

    pub(crate) fn solver_submission(&self, prepared_id: Uuid, hash: &str, budget: f64,
        executable: Option<&Path>, raw_result_id: Option<Uuid>) -> Result<Operation>
    {
        let reference = self.state.jobs.values().filter(|job| job.state() == "completed"
            && matches!(job.operation, Operation::SolverPrepare { .. }))
            .filter_map(|job| job.events.last().map(|event| &event["operation_result"]["prepared_plan"]))
            .find(|reference| reference["prepared_plan_id"] == json!(prepared_id))
            .ok_or(Error::Integrity("이 프로젝트에 등록된 준비 계획이 없습니다."))?;
        if reference["content_hash"] != hash
        {
            return Err(Error::Integrity("요청한 준비 계획의 내용 해시가 다릅니다."));
        }
        let mode = self.solver_mode(reference, executable, raw_result_id)?;
        self.solver_inputs(reference, budget, &mode, Uuid::nil())?;
        Ok(Operation::SolverRun {prepared_plan:reference.clone(), budget_seconds:budget, raw_result_id})
    }

    /// @brief 연구 재개 접수 전에 봉인한 입력 XML과 준비 참조가 실제 계획과 일치하는지 대조한다.
    pub(super) fn verify_study_preparation(&self, reference: &Value, budget: f64, executable: Option<&Path>) -> Result<()>
    {
        let mode = self.solver_mode(reference,executable,None)?;
        self.solver_inputs(reference,budget,&mode,Uuid::nil())?;
        Ok(())
    }

    /// @brief 다시 연 프로젝트에서도 접수한 openEMS 작업을 찾아 수명을 이어서 처리한다.
    pub fn desktop_active_solver_run(&self) -> Option<Uuid>
    {
        self.state.jobs.values().find(|job| matches!(job.operation, Operation::SolverRun { .. })
            && matches!(job.state(), "queued" | "preparing" | "running" | "postprocessing" | "cancel_requested"))
            .map(|job| job.id)
    }

    pub(crate) fn has_solver_work(&self) -> bool
    {
        self.desktop_active_solver_run().is_some()
    }

    pub(crate) fn tick_solver(&mut self, executable: Option<&Path>, now: i64) -> Result<()>
    {
        if let Some((key, mut task)) = self.active_solver.take()
        {
            let job = &self.state.jobs[&key];
            let state = job.state();
            let cancelled = state == "cancel_requested";
            let postprocessing = state == "postprocessing";
            if cancelled
            {
                task.request_cancel(Instant::now());
            }
            else if state == "preparing" && !matches!(job.operation, Operation::SolverRun {raw_result_id:Some(_), ..})
            {
                if let Some(pid) = task.pid()
                {
                    self.solver_event(key, "running", now, Some(("process_id", json!(pid))))?;
                }
            }
            let Some(outcome) = task.poll() else
            {
                self.active_solver = Some((key, task));
                return Ok(());
            };
            if cancelled
            {
                drop(outcome);
                return self.finish_solver(key, now, "cancelled", task.termination(), Vec::new());
            }
            let result = outcome.and_then(|staged| {
                if !postprocessing
                {
                    self.solver_event(key, "postprocessing", now, None)?;
                }
                let job = &self.state.jobs[&key];
                let size = job.output_limit_bytes.map(|limit| staged.check_output(limit)).transpose()?;
                let path = staged.publish(&self.root)?;
                self.solver_outcome(job,&path,size)
            });
            return self.finish_solver_result(key, now, result);
        }
        let Some((key, job)) = self.state.jobs.iter().filter(|(_, job)| matches!(job.operation, Operation::SolverRun { .. })
            && matches!(job.state(), "queued" | "preparing" | "running" | "postprocessing" | "cancel_requested"))
            .min_by_key(|(_, job)| job.accepted_at) else
        {
            return Ok(());
        };
        let key = *key;
        let job = job.clone();
        if job.state() != "queued"
        {
            if self.recover_published_solver(key,now)?
            {
                return Ok(());
            }
            return self.finish_solver(key, now, "interrupted", json!({"reason":"이전 연결에서 해석 작업이 중단됐습니다."}), Vec::new());
        }
        self.solver_event(key, "preparing", now, None)?;
        match self.launch_solver(executable, &job)
        {
            Ok(task) =>
            {
                if matches!(job.operation, Operation::SolverRun {raw_result_id:Some(_), ..})
                {
                    self.solver_event(key, "postprocessing", now, None)?;
                }
                self.active_solver = Some((key, task));
                Ok(())
            }
            Err(error) => self.finish_solver_result(key, now, Err(error)),
        }
    }

    pub(crate) fn stop_solver(&mut self, now: i64) -> Result<()>
    {
        if let Some((key, mut task)) = self.active_solver.take()
        {
            task.request_cancel(Instant::now());
            task.stop();
            let state = if self.state.jobs[&key].state() == "cancel_requested" { "cancelled" } else { "interrupted" };
            self.finish_solver(key, now, state, task.termination(), Vec::new())?;
        }
        Ok(())
    }

    /// @brief 게시 후 서비스 종료로 완료 접수만 남은 실행을 원래 불변 자료에서 복구한다.
    pub(super) fn recover_published_solver(&mut self, key: Uuid, now: i64) -> Result<bool>
    {
        let job = self.state.jobs.get(&key).ok_or(Error::Integrity("복구할 해석 작업을 찾을 수 없습니다."))?;
        if !matches!(job.operation, Operation::SolverRun {..}) || job.state() != "postprocessing"
        {
            return Ok(false);
        }
        let path = self.root.join("runs").join(job.run_id.to_string()).join("manifest.json");
        if !path.is_file()
        {
            return Ok(false);
        }
        let recovered = (|| {
            let directory = path.parent().ok_or(Error::Integrity("복구할 해석 실행 폴더가 없습니다."))?;
            let size = job.output_limit_bytes.map(|limit| crate::solver::bounded_output_bytes(directory,limit)).transpose()?;
            self.solver_outcome(job,&path,size)
        })();
        self.finish_solver_result(key,now,recovered)?;
        Ok(true)
    }

    /// @brief 단일 기록자를 얻은 뒤 이전 호스트가 시작한 해석의 미게시 폴더만 회수한다.
    #[cfg(windows)]
    pub(super) fn reclaim_solver_stages(&self)
    {
        let started = self.state.jobs.values().filter(|job| matches!(job.operation,Operation::SolverRun {..})
            && job.events.iter().any(|event| event["state"] == "preparing"))
            .map(|job| job.run_id).collect::<BTreeSet<_>>();
        if !started.is_empty()
        {
            crate::solver::staging::reclaim(&self.root,&started);
        }
    }

    fn launch_solver(&self, executable: Option<&Path>, job: &Job) -> Result<SolverTask>
    {
        let Operation::SolverRun {prepared_plan, budget_seconds, raw_result_id} = &job.operation else
        {
            return Err(Error::Integrity("해석 실행 작업의 입력 종류가 올바르지 않습니다."));
        };
        let mode = self.solver_mode(prepared_plan, executable, *raw_result_id)?;
        let inputs = self.solver_inputs(prepared_plan, *budget_seconds, &mode, job.run_id)?;
        SolverTask::launch(self.root.clone(), mode, inputs)
    }

    fn solver_mode(&self, prepared: &Value, executable: Option<&Path>, raw_result_id: Option<Uuid>) -> Result<SolverMode>
    {
        let Some(id) = raw_result_id else
        {
            let executable = executable.ok_or(Error::Unsupported("네이티브 openEMS 런타임이 필요합니다."))?;
            return Ok(SolverMode::OpenEms(executable.canonicalize()?));
        };
        let origin = self.completed_solver_job(id)?;
        if !matches!(&origin.operation, Operation::SolverRun {prepared_plan, ..} if prepared_plan == prepared)
        {
            return Err(Error::MissingArtifact("동일한 준비 계획의 봉인 원시 결과가 필요합니다."));
        }
        let manifest: Value = serde_json::from_slice(&self.read_solver_manifest(origin)?)?;
        let provenance = &manifest["provenance"];
        if manifest["state"] != "completed" || provenance["run_id"] != json!(id)
            || provenance["project_id"] != json!(self.id()) || provenance["prepared_plan_id"] != prepared["prepared_plan_id"]
            || provenance["prepared_plan_hash"] != prepared["content_hash"]
        {
            return Err(Error::Integrity("봉인한 원시 결과에 원래 프로젝트와 준비 계획이 일치하지 않습니다."));
        }
        Ok(SolverMode::Raw {id, directory:self.root.join("runs").join(id.to_string()), manifest})
    }

    fn solver_inputs(&self, reference: &Value, budget: f64, mode: &SolverMode, run: Uuid) -> Result<SolverInputs>
    {
        let prepared = self.read_solver_artifact(reference)?;
        if prepared["schema"] != "rfad.prepared-plan/0.1" || prepared["validation_state"] != "prepared"
            || prepared["prepared_plan_id"] != reference["prepared_plan_id"]
        {
            return Err(Error::Integrity("등록한 준비 계획의 형식 또는 식별자가 다릅니다."));
        }
        let plan = self.read_solver_artifact(&prepared["analysis_plan"])?;
        if prepared["snapshot"] != plan["snapshot"] || prepared["runtime_identity"] != plan["runtime_identity"]
        {
            return Err(Error::Integrity("같은 스냅샷으로 봉인한 준비 계획이 필요합니다."));
        }
        if let SolverMode::OpenEms(executable) = mode
        {
            if prepared["runtime_identity"]["engine_sha256"] != solver_digest(executable)?
            {
                return Err(Error::Version("해석을 준비한 네이티브 실행 파일과 현재 파일이 다릅니다."));
            }
            verify_transform(executable, &prepared["runtime_identity"])?;
        }
        let limit = plan["resource_estimate"]["max_wall_time_seconds"].as_f64().unwrap_or_default();
        if !budget.is_finite() || budget <= 0.0 || budget > limit
        {
            return Err(Error::Resource("해석 시간 예산이 불변 분석 계획의 상한을 넘었습니다."));
        }
        let report = self.read_pcb_preparation_report(&prepared["preparation_artifact"], &prepared["analysis_plan"],
            &prepared["snapshot"])?;
        if report["runtime_identity"] != prepared["runtime_identity"]
        {
            return Err(Error::Integrity("준비 산출물이 분석 계획의 봉인 기록과 다릅니다."));
        }
        let expected = prepare_native_plan(&plan)?;
        let refs = report["native_input"].as_array().filter(|refs| refs.len() == expected.xml.len())
            .ok_or(Error::Integrity("준비한 CSXCAD 입력의 수가 분석 계획의 포트 수와 다릅니다."))?;
        let xml: Vec<_> = refs.iter().map(|reference| self.read_artifact_reference(reference, 4 * 1024 * 1024))
            .collect::<Result<_>>()?;
        if xml.iter().zip(&expected.xml).any(|(actual, expected)| actual.as_slice() != expected.as_bytes())
        {
            return Err(Error::Integrity("실행할 입력이 불변 계획에서 만든 CSXCAD 모델과 다릅니다."));
        }
        Ok(SolverInputs {plan, prepared_ref:reference.clone(), xml, run, timeout:budget})
    }

    fn solver_event(&mut self, key: Uuid, state: &str, now: i64, extra: Option<(&str, Value)>) -> Result<()>
    {
        let mut updated = self.state.clone();
        updated.jobs.get_mut(&key).expect("접수한 해석 작업이 필요합니다.").add_event(state, now, extra);
        self.publish_state(updated)
    }

    /// @brief 실행이 접수한 분석 계획에서 파생 개정의 실제 원본을 확인한다.
    pub(crate) fn grid_source_for_solver_run(&self, run: Uuid, provenance: &Value) -> Result<Value>
    {
        let job = self.state.jobs.values().find(|job| job.run_id == run)
            .ok_or(Error::Integrity("파생 설계 해석의 소유 작업을 찾을 수 없습니다."))?;
        let Operation::SolverRun {prepared_plan,..} = &job.operation
        else
        {
            return Err(Error::Integrity("파생 설계 해석의 준비 참조가 없습니다."));
        };
        let prepared = self.read_solver_artifact(prepared_plan)?;
        let snapshot = &prepared["snapshot"];
        if provenance["prepared_plan_id"] != prepared_plan["prepared_plan_id"]
            || provenance["prepared_plan_hash"] != prepared_plan["content_hash"]
            || provenance["analysis_plan_id"] != prepared["analysis_plan"]["plan_id"]
            || provenance["source_hash"] != snapshot["content_hash"]
            || provenance["revision_id"] != snapshot["revision_id"] || provenance["grid_candidate"] != snapshot["grid_candidate"]
        {
            return Err(Error::Integrity("실행이 공개한 파생 개정과 준비 참조가 다릅니다."));
        }
        let plan = self.read_solver_artifact(&prepared["analysis_plan"])?;
        let source = self.frozen_grid_source(snapshot)?;
        if plan["snapshot"] != *snapshot || plan["source_semantics"] != source
        {
            return Err(Error::Integrity("파생 스냅샷이 봉인 분석 계획의 설계와 다릅니다."));
        }
        Ok(source)
    }

    fn solver_outcome(&self, job: &Job, manifest: &Path, output_size: Option<u64>) -> Result<(Value, Vec<Value>)>
    {
        let Operation::SolverRun {prepared_plan, raw_result_id, ..} = &job.operation else
        {
            return Err(Error::Integrity("완료한 해석 실행의 준비 참조가 없습니다."));
        };
        let prepared = self.read_solver_artifact(prepared_plan)?;
        let plan = self.read_solver_artifact(&prepared["analysis_plan"])?;
        let is_reference = plan["analysis_profile"] == NATIVE_REFERENCE_PROFILE;
        let network = self.openems_network(job.run_id)?;
        let provenance = &network["provenance"];
        if provenance["prepared_plan_id"] != prepared_plan["prepared_plan_id"] || provenance["prepared_plan_hash"] != prepared_plan["content_hash"]
            || provenance["analysis_plan_id"] != prepared["analysis_plan"]["plan_id"]
            || provenance["source_hash"] != prepared["snapshot"]["content_hash"]
            || provenance["raw_result_id"] != json!(raw_result_id)
            || (is_reference && provenance["analysis_profile"] != NATIVE_REFERENCE_PROFILE)
            || (raw_result_id.is_some() && provenance["execution_mode"] != "postprocess_only")
        {
            return Err(Error::Integrity("게시한 복소 결과가 접수한 준비 계획에 속하지 않습니다."));
        }
        let bytes = read_limited(manifest, 1024 * 1024)?;
        let record: Value = serde_json::from_slice(&bytes)?;
        let mut artifacts = Vec::new();
        let base = format!("{}/runs/{}", self.api_path()?, job.run_id);
        let mut normalized = None;
        let mut radiation = None;
        let mut independent_reference = None;
        for row in record["artifacts"].as_array().ok_or(Error::Integrity("해석 산출물 목록이 없습니다."))?
        {
            let name = row["uri"].as_str().ok_or(Error::Integrity("해석 산출물 이름이 없습니다."))?;
            crate::archive::validate_path(name)?;
            let path = manifest.parent().expect("해석 매니페스트에 실행 폴더가 필요합니다.").join(name);
            let raw = read_limited(&path, 16 * 1024 * 1024)?;
            if sha256(&raw) != row["sha256"] || row["bytes"] != raw.len()
            {
                return Err(Error::Integrity("해석 산출물의 게시 해시가 다릅니다."));
            }
            let item = json!({"uri":format!("{base}/{name}"),"sha256":row["sha256"],"bytes":row["bytes"]});
            let role = match name
            {
                "network.json" if is_reference => "network_dataset".to_owned(),
                "network.json" | "normalized.json" =>
                {
                    normalized = Some(item.clone());
                    "normalized_result".to_owned()
                }
                "radiation.json" if is_reference =>
                {
                    radiation = Some(item.clone());
                    "radiation_result".to_owned()
                }
                "independent-reference.json" if is_reference =>
                {
                    independent_reference = Some(item.clone());
                    "independent_reference".to_owned()
                }
                "network.s1p" | "network.s2p" => "touchstone".to_owned(),
                _ => format!("raw/{name}"),
            };
            artifacts.push(artifact_role(&role, &item));
        }
        let normalized = normalized.ok_or(Error::Integrity("정규 복소 해석 결과가 없습니다."))?;
        artifacts.push(artifact_role("raw_manifest", &json!({
            "uri":format!("{base}/manifest.json"),"sha256":sha256(&bytes),"bytes":bytes.len(),
        })));
        let mut result = json!({"artifact_id":job.run_id,"normalized_result":normalized,"assessment":{},
            "snapshot":prepared["snapshot"],"profile":plan["analysis_profile"]});
        if is_reference
        {
            result["radiation_result"] = radiation.ok_or(Error::MissingArtifact("고정 PEC의 NF2FF 결과가 필요합니다."))?;
            result["independent_reference"] = independent_reference
                .ok_or(Error::MissingArtifact("고정 PEC의 독립 참조 비교가 필요합니다."))?;
            result["assessment"] = json!({"status": "computed_unvalidated", "physics_validated": false,
                "converged": true, "finite_samples": true});
        }
        if let Some(size) = output_size
        {
            result["storage_bytes"] = json!(size);
        }
        Ok((result,artifacts))
    }

    fn finish_solver_result(&mut self, key: Uuid, now: i64, result: Result<(Value, Vec<Value>)>) -> Result<()>
    {
        match result
        {
            Ok((value, artifacts)) => self.finish_solver(key, now, "completed", value, artifacts),
            Err(error) =>
            {
                let message = error.to_string();
                let mut value = json!({"code":message.split_whitespace().next().unwrap_or("E_DISK"),"message_ko":message});
                if let Error::Diagnostic { details, .. } = &error
                    && let Some(termination) = details.get("native_termination")
                {
                    value["details"] = json!({"native_termination":termination});
                }
                self.finish_solver(key, now, "failed", value, Vec::new())
            }
        }
    }

    fn finish_solver(&mut self, key: Uuid, now: i64, status: &str, value: Value, artifacts: Vec<Value>) -> Result<()>
    {
        let mut state = self.state.clone();
        let job = state.jobs.get_mut(&key).expect("접수한 해석 작업이 필요합니다.");
        let name = match status
        {
            "completed" => "operation_result",
            "failed" => "error",
            _ => "native_process",
        };
        job.add_event(status, now, Some((name, value.clone())));
        let event = job.events.last_mut().expect("해석 작업 종료 이벤트가 필요합니다.");
        if status == "completed" || value["termination_confirmed"] == true
        {
            event["termination_confirmed"] = json!(true);
        }
        job.artifacts = artifacts;
        if status == "completed" && value["profile"] != NATIVE_REFERENCE_PROFILE
        {
            state.latest_solver_job = Some(job.id);
        }
        self.publish_state(state)
    }

    pub(super) fn publish_solver_plan(&self, run: Uuid, plan: &Value) -> Result<Value>
    {
        let folder = self.solver_folder(run)?;
        let artifact = self.seal_solver_file(&folder, "analysis-plan.json", &canonical_bytes(plan)?)?;
        Ok(json!({
            "analysis_plan":{"plan_id":plan["plan_id"],"content_hash":canonical_hash(plan)?,"artifact":artifact},
            "profile":plan["analysis_profile"],"model_report":plan["model_report"],"resource_estimate":plan["resource_estimate"],
            "prepared_artifacts":[artifact_role("analysis_plan",&artifact)],
        }))
    }

    pub(super) fn publish_solver_preparation(&self, run: Uuid, reference: &Value, prepared_id: Uuid, budget: f64, output_limit: Option<u64>)
        -> Result<Value>
    {
        let start = Instant::now();
        let limit = Duration::try_from_secs_f64(budget).map_err(|_| Error::Resource("준비 시간 제한을 읽을 수 없습니다."))?;
        let plan = self.read_solver_artifact(reference)?;
        let inputs = prepare_native_plan(&plan)?;
        if start.elapsed() >= limit
        {
            return Err(Error::Resource("CSXCAD 입력 준비의 시간 제한을 초과했습니다."));
        }
        let folder = self.solver_folder(run)?;
        let xml: Vec<_> = inputs.xml.iter().enumerate().map(|(index, xml)| {
            let name = format!("excitation-{}.xml",index+1);
            super::network_import::reference(&format!("{folder}/{name}"),xml.as_bytes())
        }).collect();
        let mut report = json!({
            "schema":"rfad.preparation-artifact/0.1","analysis_plan":reference,"snapshot":plan["snapshot"],
            "runtime_identity":plan["runtime_identity"],"native_input":xml,"mesh_statistics":inputs.mesh_statistics,
            "consumption_report":plan["case"]["projection"],"normalization":{"wave_definition":"power","phasor_convention":"exp(+j*omega*t)"},
        });
        if plan["analysis_profile"] == NATIVE_REFERENCE_PROFILE
        {
            report["profile"] = json!(NATIVE_REFERENCE_PROFILE);
            report["analysis_plan_id"] = plan["plan_id"].clone();
            report["analysis_plan_hash"] = reference["content_hash"].clone();
            report["normalization"] = plan["normalization"].clone();
            report["radiation_recording"] = plan["case"]["radiation_recording"].clone();
            report["consumption_report"] = json!({
                "schema": "rfad.openems-reference-consumption/0.1", "analysis_plan_id": plan["plan_id"],
                "source": "explicit_reference_case", "consumed_case": plan["case"],
                "project_geometry_consumed": false, "project_materials_consumed": false,
                "reference_scope": plan["model_report"]["reference_scope"], "fdtd_executed": false, "physics_validated": false
            });
        }
        let report_bytes = canonical_bytes(&report)?;
        let preparation = super::network_import::reference(&format!("{folder}/preparation.json"),&report_bytes);
        let prepared = json!({
            "schema":"rfad.prepared-plan/0.1","prepared_plan_id":prepared_id,"analysis_plan":reference,"snapshot":plan["snapshot"],
            "preparation_artifact":preparation,"runtime_profile":plan["runtime_profile"],"runtime_identity":plan["runtime_identity"],
            "validation_state":"prepared",
        });
        let prepared_bytes = canonical_bytes(&prepared)?;
        let bytes = inputs.xml.iter().map(|input| input.len() as u64).sum::<u64>() + (report_bytes.len()+prepared_bytes.len()) as u64;
        if output_limit.is_some_and(|limit| bytes > limit)
        {
            return Err(Error::Resource("CSXCAD 준비의 실제 바이트가 연구의 남은 디스크 예산을 초과했습니다."));
        }
        for (index,input) in inputs.xml.iter().enumerate()
        {
            self.seal_solver_file(&folder,&format!("excitation-{}.xml",index+1),input.as_bytes())?;
        }
        if start.elapsed() >= limit
        {
            return Err(Error::Resource("네이티브 입력을 봉인하는 동안 준비 시간 제한을 초과했습니다."));
        }
        self.seal_solver_file(&folder,"preparation.json",&report_bytes)?;
        let artifact = self.seal_solver_file(&folder,"prepared-plan.json",&prepared_bytes)?;
        let mut artifacts = vec![artifact_role("prepared_plan",&artifact), artifact_role("preparation_artifact",&preparation)];
        artifacts.extend(xml.iter().map(|reference| artifact_role("native_input",reference)));
        Ok(json!({
            "prepared_plan":{"prepared_plan_id":prepared_id,"content_hash":canonical_hash(&prepared)?,"artifact":artifact},
            "preparation_artifact":preparation,"mesh_statistics":inputs.mesh_statistics,
            "prepared_artifacts":artifacts,
        }))
    }

    /// @brief 완료 결과의 소유 스냅샷과 봉인된 준비·분석 계획을 대조한다.
    pub(super) fn sealed_pcb_result(&self, identity: Uuid) -> Result<(Value,Value)>
    {
        let job = self.completed_solver_job(identity)?;
        let operation = job.events.last().and_then(|event| event.get("operation_result"))
            .filter(|operation| operation["profile"] == NATIVE_PCB_PROFILE)
            .ok_or(Error::MissingArtifact("이 프로젝트의 사용자 PCB 해석 결과를 찾지 못했습니다."))?;
        let Operation::SolverRun {prepared_plan,..} = &job.operation else
        {
            return Err(Error::Integrity("결과의 준비 계획 참조가 없습니다."));
        };
        let prepared = self.read_solver_artifact(prepared_plan)?;
        let reference = &prepared["analysis_plan"];
        let plan = self.read_solver_artifact(reference)?;
        let snapshot = &operation["snapshot"];
        let source = self.frozen_source(snapshot)?;
        if operation["artifact_id"] != json!(job.run_id) || plan["plan_id"] != reference["plan_id"]
            || plan["analysis_profile"] != NATIVE_PCB_PROFILE || prepared["snapshot"] != *snapshot || plan["snapshot"] != *snapshot
            || plan["source_semantics"] != source || !plan["case"]["settings"].is_object()
        {
            return Err(Error::Integrity("결과와 원래 해석 계획의 개정 또는 해시가 다릅니다."));
        }
        Ok((reference.clone(),plan))
    }

    /// @brief 포트별 네이티브 입력을 참조하는 준비 보고서의 해시와 원래 계획·스냅샷을 검증한다.
    pub(super) fn read_pcb_preparation_report(&self, report: &Value, analysis: &Value, snapshot: &Value) -> Result<Value>
    {
        let bytes = self.read_artifact_reference(report, 4 * 1024 * 1024)?;
        let report: Value = serde_json::from_slice(&bytes)?;
        if report["analysis_plan"] != *analysis || report["snapshot"] != *snapshot
            || report["schema"] != "rfad.preparation-artifact/0.1"
        {
            return Err(Error::Integrity("준비 산출물이 분석 계획의 봉인 기록과 다릅니다."));
        }
        Ok(report)
    }

    pub(super) fn read_solver_artifact(&self, reference: &Value) -> Result<Value>
    {
        let bytes = self.read_artifact_reference(&reference["artifact"], 256 * 1024)?;
        let value = serde_json::from_slice(&bytes)?;
        if canonical_bytes(&value)? != bytes || reference["content_hash"] != canonical_hash(&value)?
        {
            return Err(Error::Integrity("봉인한 해석 계획의 실제 내용 또는 정규 바이트가 다릅니다."));
        }
        Ok(value)
    }

    pub(super) fn solver_folder(&self, run: Uuid) -> Result<String>
    {
        let relative = format!("{}/solver-artifacts/{run}", self.api_path()?);
        self.owned_subfolder(&relative)?;
        Ok(relative)
    }

    pub(super) fn seal_solver_file(&self, folder: &str, filename: &str, bytes: &[u8]) -> Result<Value>
    {
        let uri = format!("{folder}/{filename}");
        let path = self.root.join(&uri);
        let reference = json!({"uri":uri,"sha256":sha256(bytes),"bytes":bytes.len()});
        match write_immutable(&path, bytes)
        {
            Ok(()) => (),
            Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::AlreadyExists =>
            {
                if !fs::symlink_metadata(&path)?.file_type().is_file()
                    || self.read_artifact_reference(&reference, bytes.len() as u64)? != bytes
                {
                    return Err(Error::Integrity("이전 해석 준비 파일이 같은 접수의 원본과 다릅니다."));
                }
            }
            Err(error) => return Err(error),
        }
        Ok(reference)
    }
}

fn artifact_role(role: &str, reference: &Value) -> Value
{
    let mut entry = reference.clone();
    entry["role"] = json!(role);
    entry
}
