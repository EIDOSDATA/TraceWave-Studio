//! @brief 공개 해석 계획과 준비 결과의 불변 참조를 기록한다.

use super::*;
use crate::solver::{make_native_plan, prepare_native_plan, solver_digest};
use std::time::Duration;

impl Project
{
    pub(crate) fn solver_plan(&self, snapshot_id: Uuid, hash: &str, settings: Value, executable: &Path) -> Result<Operation>
    {
        let snapshot = self.frozen_snapshot(snapshot_id, hash)?;
        let source = self.frozen_source(&snapshot)?;
        let plan = make_native_plan(snapshot, source, settings, executable)?;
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
        if !budget.is_finite() || budget <= 0.0 || budget > plan["resource_estimate"]["max_wall_time_seconds"].as_f64().unwrap_or_default()
        {
            return Err(Error::Resource("준비 시간 제한이 분석 계획의 실행 예산을 벗어납니다."));
        }
        Ok(Operation::SolverPrepare { analysis_plan:reference.clone(), prepared_id:Uuid::new_v4(), budget_seconds:budget })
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

    pub(super) fn publish_solver_preparation(&self, run: Uuid, reference: &Value, prepared_id: Uuid, budget: f64)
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
        let xml = [
            self.seal_solver_file(&folder, "excitation-1.xml", inputs.xml[0].as_bytes())?,
            self.seal_solver_file(&folder, "excitation-2.xml", inputs.xml[1].as_bytes())?,
        ];
        let report = json!({
            "schema":"rfad.preparation-artifact/0.1","analysis_plan":reference,"snapshot":plan["snapshot"],
            "runtime_identity":plan["runtime_identity"],"native_input":xml,"mesh_statistics":inputs.mesh_statistics,
            "consumption_report":plan["case"]["projection"],"normalization":{"wave_definition":"power","phasor_convention":"exp(+j*omega*t)"},
        });
        if start.elapsed() >= limit
        {
            return Err(Error::Resource("네이티브 입력을 봉인하는 동안 준비 시간 제한을 초과했습니다."));
        }
        let preparation = self.seal_solver_file(&folder, "preparation.json", &canonical_bytes(&report)?)?;
        let prepared = json!({
            "schema":"rfad.prepared-plan/0.1","prepared_plan_id":prepared_id,"analysis_plan":reference,"snapshot":plan["snapshot"],
            "preparation_artifact":preparation,"runtime_profile":plan["runtime_profile"],"runtime_identity":plan["runtime_identity"],
            "validation_state":"prepared",
        });
        let artifact = self.seal_solver_file(&folder, "prepared-plan.json", &canonical_bytes(&prepared)?)?;
        Ok(json!({
            "prepared_plan":{"prepared_plan_id":prepared_id,"content_hash":canonical_hash(&prepared)?,"artifact":artifact},
            "preparation_artifact":preparation,"mesh_statistics":inputs.mesh_statistics,
            "prepared_artifacts":[artifact_role("prepared_plan",&artifact), artifact_role("preparation_artifact",&preparation),
                artifact_role("native_input",&xml[0]), artifact_role("native_input",&xml[1])],
        }))
    }

    fn read_solver_artifact(&self, reference: &Value) -> Result<Value>
    {
        let bytes = self.read_artifact_reference(&reference["artifact"], 256 * 1024)?;
        let value = serde_json::from_slice(&bytes)?;
        if canonical_bytes(&value)? != bytes || reference["content_hash"] != canonical_hash(&value)?
        {
            return Err(Error::Integrity("봉인한 해석 계획의 실제 내용 또는 정규 바이트가 다릅니다."));
        }
        Ok(value)
    }

    fn solver_folder(&self, run: Uuid) -> Result<String>
    {
        let relative = format!("{}/solver-artifacts/{run}", self.api_path()?);
        crate::archive::validate_path(&relative)?;
        let mut path = self.root.clone();
        for segment in relative.split('/')
        {
            path.push(segment);
            match fs::create_dir(&path)
            {
                Ok(()) => (),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(error) => return Err(error.into()),
            }
            if !fs::symlink_metadata(&path)?.file_type().is_dir() || path.canonicalize()? != path
            {
                return Err(Error::Conflict("해석 산출물의 경로가 프로젝트 안의 일반 폴더와 다릅니다."));
            }
        }
        Ok(relative)
    }

    fn seal_solver_file(&self, folder: &str, filename: &str, bytes: &[u8]) -> Result<Value>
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
