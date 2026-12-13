//! @brief STEP 원 게시와 재검수에서 실제 봉인한 표시 메시만 읽는다.

use super::{CadPurpose, Job, Operation, Project};
use crate::{CadMesh, Error, Result};
use crate::mesh::CAD_PROFILE;
use serde_json::{Value, json};
use uuid::Uuid;

#[cfg(test)]
mod tests;

const FILE_LIMIT: u64 = 64 * 1024 * 1024;

/// @brief 다른 개정의 해석이나 일반 형상 매니페스트는 STEP 투영으로 열지 않는다.
struct Selection<'a>
{
    revision: Uuid,
    snapshot: Uuid,
    manifest: &'a str,
}

impl Project
{
    /// @brief 데스크톱 출력 상세에서 요청한 원본 입력과 게시 해시를 잠근 채 메시를 확인한다.
    #[doc(hidden)]
    pub fn desktop_step_mesh(
        &self, job: Uuid, revision: Uuid, snapshot: Uuid, manifest: &str,
    ) -> Result<CadMesh>
    {
        let selection = Selection { revision, snapshot, manifest };
        let selected = self.completed_step_record(job)?;
        let original = match &selected.operation
        {
            Operation::Cad { purpose: CadPurpose::Step, .. } => selected,
            Operation::CadVerify { original_job_id, manifest_sha256, .. } =>
            {
                let check = self.export_get(job)?;
                if manifest_sha256 != manifest || check["result"]["original_job_id"] != json!(original_job_id)
                    || check["result"]["source_manifest_sha256"] != manifest
                    || check["snapshot"]["revision_id"] != json!(revision)
                    || check["snapshot"]["snapshot_id"] != json!(snapshot)
                {
                    return Err(Error::Conflict("STEP 재검수의 원래 게시 작업 또는 입력 개정이 다릅니다."));
                }
                self.completed_step_record(*original_job_id)?
            }
            _ => return Err(Error::Unsupported("STEP 게시 또는 해당 재검수를 선택하세요.")),
        };
        let Operation::Cad { purpose: CadPurpose::Step, snapshot, worker_sha256 } = &original.operation else
        {
            return Err(Error::Integrity("재검수에서 참조한 게시가 STEP 실행이 아닙니다."));
        };
        let record = self.export_get(original.id)?;
        if record["snapshot"] != *snapshot || record["manifest"]["runtime"]["worker_sha256"].as_str() != Some(worker_sha256.as_str())
        {
            return Err(Error::Integrity("원래 STEP 실행의 스냅샷 또는 작업자 해시가 다릅니다."));
        }
        let projection = selection.verify(&record, original.run_id)?;
        let step = reference(projection, "step")?;
        self.read_artifact_reference(step, FILE_LIMIT)?;
        let mesh = self.decode_cad_mesh(projection)?;
        if record["result"]["body_count"] != json!(mesh.bodies.len())
        {
            return Err(Error::Integrity("등록한 STEP 몸체 수와 표시 메시가 다릅니다."));
        }
        Ok(mesh)
    }

    /// @brief 현재 프로젝트가 가진 완료 작업만 대상으로 한다.
    fn completed_step_record(&self, id: Uuid) -> Result<&Job>
    {
        self.state.jobs.values().find(|job| job.id == id && job.state() == "completed")
            .ok_or(Error::Conflict("현재 프로젝트에서 완료된 STEP 작업을 찾을 수 없습니다."))
    }
}

impl Selection<'_>
{
    /// @brief 저장한 요청과 원 게시, 실행, 봉인 입력 및 매니페스트의 산출물 참조를 대조한다.
    fn verify<'a>(&self, record: &'a Value, run: Uuid) -> Result<&'a Value>
    {
        let projection = &record["manifest"];
        let result = &record["result"];
        let input = &record["snapshot"];
        if !crate::archive::valid_digest(self.manifest) || record["manifest_sha256"] != self.manifest
            || input["revision_id"] != json!(self.revision) || input["snapshot_id"] != json!(self.snapshot)
        {
            return Err(Error::Conflict("선택한 STEP 원본의 입력 개정이나 게시 해시가 달라졌습니다."));
        }
        if record["operation_method"] != "export.build" || record["profile"] != CAD_PROFILE
            || projection["projection_purpose"] != "step" || result["projection_purpose"] != "step"
            || projection["run_id"] != json!(run) || projection["snapshot"] != *input || result["snapshot"] != *input
        {
            return Err(Error::Integrity("STEP 게시 실행과 표시 자료의 원본이 다릅니다."));
        }
        for role in ["display_mesh", "sidecar", "step"]
        {
            let source = reference(projection, role)?;
            if reference(result, role)? != source || source["run_id"] != json!(run)
                || source["snapshot_id"] != json!(self.snapshot) || source["profile_id"] != CAD_PROFILE
            {
                return Err(Error::Integrity("STEP 게시와 매니페스트에 등록한 표시 자료가 다릅니다."));
            }
        }
        Ok(projection)
    }
}

/// @brief 원 게시에 유일하게 등록된 산출물의 길이와 해시 형식을 읽기 전에 확인한다.
fn reference<'a>(value: &'a Value, role: &str) -> Result<&'a Value>
{
    let mut matching = value["artifacts"].as_array().into_iter().flatten().filter(|item| item["role"] == role);
    let item = matching.next().ok_or(Error::MissingArtifact("STEP 게시의 표시 자료가 누락되었습니다."))?;
    if matching.next().is_some() || !item["sha256"].as_str().is_some_and(crate::archive::valid_digest)
    {
        return Err(Error::Integrity("중복된 STEP 산출물 또는 잘못된 해시가 있습니다."));
    }
    if !item["bytes"].as_u64().is_some_and(|bytes| (1..=FILE_LIMIT).contains(&bytes))
    {
        return Err(Error::Resource("STEP 표시 자료의 크기가 허용 범위를 벗어났습니다."));
    }
    Ok(item)
}
