//! @brief 완료된 작업의 봉인 자료를 검수 reader와 새 작업의 결과에 연결한다.

use super::*;
use crate::cadrun::{StepSource, validate_step_report};

#[cfg(test)]
mod recorded;

impl Project
{
    /// @brief 원본 작업과 매니페스트 해시를 대조하고 검수에 사용할 STEP과 B-rep를 읽는다.
    pub(crate) fn step_source(&self, original_id: Uuid, manifest_sha256: &str) -> Result<StepSource>
    {
        let Some(original) = self.state.jobs.values().find(|job| job.id == original_id && job.state() == "completed") else
        {
            return Err(Error::NotFound("현재 프로젝트의 완료한 STEP 발행 작업이 필요합니다."));
        };
        let Operation::Cad {snapshot,worker_sha256,purpose} = &original.operation else
        {
            return Err(Error::NotFound("현재 프로젝트의 완료한 STEP 발행 작업이 필요합니다."));
        };
        let result = &original.events.last().expect("완료 이벤트가 필요합니다.")["operation_result"];
        let artifacts = result["artifacts"].as_array().ok_or(Error::Integrity("완료한 STEP 파일의 역할이 필요합니다."))?;
        let roles: BTreeMap<_,_> = artifacts.iter().filter_map(|item| Some((item["role"].as_str()?,item))).collect();
        if roles.len() != artifacts.len() || roles.len() != 6
        {
            return Err(Error::Integrity("원본 STEP 파일 목록이 올바르지 않습니다."));
        }
        let artifact = |role| roles.get(role).copied().ok_or(Error::Integrity("원본 STEP 파일 역할을 찾을 수 없습니다."));
        let manifest_ref = artifact("manifest")?;
        if manifest_ref["sha256"] != manifest_sha256
        {
            return Err(Error::Conflict("검토한 STEP 매니페스트의 해시가 달라졌습니다."));
        }
        let read_json = |role| -> Result<Value> {
            Ok(serde_json::from_slice(&self.read_artifact_reference(artifact(role)?,1024 * 1024)?)?)
        };
        let manifest = read_json("manifest")?;
        let original_refs: Vec<_> = artifacts.iter().filter(|item| item["role"] != "manifest").collect();
        if manifest["schema"] != "rfad.cad-manifest/0.1" || manifest["status"] != "generated_unverified"
            || manifest["snapshot"] != *snapshot || manifest["run_id"] != json!(original.run_id)
            || manifest["artifacts"] != json!(original_refs) || manifest["runtime"]["worker_sha256"] != worker_sha256.as_str()
        {
            return Err(Error::Integrity("원본 STEP 매니페스트가 완료 작업과 다릅니다."));
        }
        let snapshot_id: Uuid = serde_json::from_value(snapshot["snapshot_id"].clone())?;
        if self.registered_snapshot(snapshot_id)?.as_ref() != Some(snapshot)
        {
            return Err(Error::Integrity("출력의 스냅샷이 원본 프로젝트에 등록되지 않았습니다."));
        }
        let document = self.frozen_source(snapshot)?;
        let sidecar = read_json("sidecar")?;
        let validation = read_json("validation")?;
        if sidecar["schema"] != "rfad.step-sidecar/0.1" || sidecar["profile"] != CAD_PROFILE || sidecar["unit"] != "mm"
            || sidecar["run_id"] != manifest["run_id"] || sidecar["snapshot"] != *snapshot
            || sidecar["source_semantics"] != document || sidecar["projection_sha256"] != manifest["input_sha256"]
            || sidecar["verification"] != validation
        {
            return Err(Error::Integrity("STEP 부속 파일의 단위, 원본 또는 검증 기록이 다릅니다."));
        }
        crate::cadrun::validate_step_placement(&sidecar["body_map"], &validation)?;
        let body_ids: Vec<_> = sidecar["body_map"].as_array().into_iter().flatten().filter_map(|body| body["id"].as_str()).collect();
        if body_ids.is_empty() || body_ids.len() > 256 || result["body_count"].as_u64() != Some(body_ids.len() as u64)
        {
            return Err(Error::Integrity("STEP의 원본 몸체 목록이 유효하지 않습니다."));
        }
        self.read_artifact_reference(artifact("display_mesh")?,16 * 1024 * 1024)?;
        let step = self.read_artifact_reference(artifact("step")?,64 * 1024 * 1024)?;
        let brep = self.read_artifact_reference(artifact("brep")?,64 * 1024 * 1024)?;
        let header = ap242_schema(&step).filter(|schema| result["step_schema"] == *schema)
            .ok_or(Error::Integrity("재수신할 STEP 파일의 AP242 헤더가 다릅니다."))?;
        let mut binding = json!({"schema":"rfad.step-verification-input/0.1","profile":CAD_PROFILE,"snapshot":snapshot,
            "original_job_id":original_id,"original_run_id":original.run_id,"source_manifest_sha256":manifest_sha256,
            "step_schema":header,"step_sha256":artifact("step")?["sha256"],"brep_sha256":artifact("brep")?["sha256"],
            "body_ids":body_ids,"solid_count":result["solid_count"],"via_contacts":validation["via_contacts"]});
        if let Some(placement) = validation.get("environment_placement")
        {
            binding["environment_placement"] = placement.clone();
        }
        if let Some(sources) = validation.get("environment_sources")
        {
            if sidecar["environment_sources"] != *sources
            {
                return Err(Error::Integrity("봉인한 외부 STEP의 원본 검증 자료가 다릅니다."));
            }
            binding["environment_sources"] = sources.clone();
        }
        Ok(StepSource {snapshot:snapshot.clone(),document,purpose:*purpose,binding,files:[step,brep]})
    }

    pub(super) fn reception_outcome(&self, run: Uuid, original: Uuid, digest: &str, worker_sha256: &str, path: &Path) -> Result<Value>
    {
        let original = self.step_source(original,digest)?;
        let raw = read_limited(path,1024 * 1024)?;
        let manifest: Value = serde_json::from_slice(&raw)?;
        if manifest["schema"] != "rfad.step-verification-manifest/0.1" || manifest["status"] != "generated_unverified"
            || manifest["run_id"] != json!(run) || manifest["snapshot"] != original.snapshot
            || manifest["original_job_id"] != original.binding["original_job_id"] || manifest["source_manifest_sha256"] != digest
            || manifest["runtime"]["worker_sha256"] != worker_sha256
        {
            return Err(Error::Integrity("새 STEP 검수의 매니페스트가 원본 작업과 다릅니다."));
        }
        let mut artifacts = manifest["artifacts"].as_array().filter(|items| items.len() == 1 && items[0]["role"] == "verification")
            .cloned().ok_or(Error::Integrity("새 STEP 검수 보고서가 한 건 필요합니다."))?;
        let report: Value = serde_json::from_slice(&self.read_artifact_reference(&artifacts[0],1024 * 1024)?)?;
        if report["schema"] != "rfad.step-verification/0.1" || report["status"] != "generated_unverified"
            || report["run_id"] != json!(run) || report["snapshot"] != original.snapshot || report["input"] != original.binding
            || report["physics_verified"] != false || report["manufacturing_verified"] != false
        {
            return Err(Error::Integrity("새 STEP 검수 보고서에 연결한 원본이 다릅니다."));
        }
        validate_step_report(&report["verification"],&original.binding)?;
        artifacts.push(json!({"artifact_id":Uuid::new_v5(&run,b"verification-manifest"),
            "uri":format!("{}/artifacts/{run}/manifest.json",self.api_path()?),
            "sha256":sha256(&raw),"bytes":raw.len(),"producer":"rfad.step-verification/0.1","role":"manifest",
            "media_type":"application/json","run_id":run,"snapshot_id":manifest["snapshot"]["snapshot_id"],
            "status":"generated_unverified","profile_id":CAD_PROFILE}));
        let mut summary = report["verification"].clone();
        summary.as_object_mut().expect("검수 보고서가 객체여야 합니다.").remove("bodies");
        Ok(json!({"snapshot":original.snapshot,"profile":CAD_PROFILE,"status":"generated_unverified","artifacts":artifacts,
            "original_job_id":manifest["original_job_id"],"source_manifest_sha256":digest,"verification":summary,
            "step_schema":original.binding["step_schema"],"body_count":original.binding["body_ids"].as_array().map_or(0,Vec::len),
            "solid_count":original.binding["solid_count"],"kernel_independent":false,"physics_verified":false,"manufacturing_verified":false}))
    }
}
