//! @brief 저장 개정에 봉인한 STEP과 새 원본의 검증 및 OCCT 검토를 공유한다.

use super::{Error, Project, Result, Section, Uuid, Value, physical_setup};
use crate::cadrun::{cad_worker_digest, inspect_step, saved_step_bytes};
use std::path::Path;

/// @brief 작업자와 원본의 지문 및 고체 수를 확인한 보고서만 데스크톱에 전달한다.
pub(super) fn inspect_source(worker: &Path, source: &Value, bytes: &[u8], revision: Uuid) -> Result<Value>
{
    let digest = cad_worker_digest(worker)?;
    let mut report = inspect_step(worker, bytes, &digest)?;
    if report["sha256"] != source["sha256"] || report["solid_count"].as_u64().unwrap_or_default() == 0
    {
        return Err(Error::Integrity("검토한 STEP의 원본 해시 또는 고체 수가 유효하지 않습니다."));
    }
    report["name"] = source["name"].clone();
    report["revision_id"] = Value::String(revision.to_string());
    report["worker_sha256"] = Value::String(digest);
    Ok(report)
}

impl Project
{
    /// @brief 현재 개정이 유지되고 CAD 작업자가 비어 있을 때만 새 검토나 등록을 허용한다.
    pub(super) fn check_desktop_step(&self, expected: Uuid) -> Result<()>
    {
        if self.head() != expected
        {
            return Err(Error::Conflict("현재 개정에서 외부 STEP을 다시 조회하십시오."));
        }
        if self.has_cad_work()
        {
            return Err(Error::Resource("다른 CAD 작업이 끝난 뒤 외부 STEP을 검토하십시오."));
        }
        Ok(())
    }

    /// @brief 저장된 물체의 파일 이름·청크·SHA-256을 대조하고 확인한 원본만 반환한다.
    pub(crate) fn saved_part_step(&self, revision: Uuid, id: Uuid) -> Result<(Value, Vec<u8>)>
    {
        let document = self.read_revision(revision)?;
        let setup = physical_setup::model(&document)?;
        let mut part = physical_setup::record(&setup, Section::Part, Some(id))?;
        if part["kind"] != "step" || part["step"].is_null()
        {
            return Err(Error::Schema("저장된 외부 STEP 원본이 없습니다."));
        }
        let source = part["step"].take();
        let bytes = saved_step_bytes(&source)?;
        Ok((source, bytes))
    }

    /// @brief 현재 개정의 봉인 원본에서 길이 단위, 고체 수와 경계를 읽는다.
    /// @details 원본 형상과 프로젝트에서 이동·회전한 배치는 별개다. 원본 교체 권한을 발급하지 않는다.
    pub fn inspect_desktop_part_step(&self, expected: Uuid, id: Uuid, worker: &Path) -> Result<Value>
    {
        let inspect = self.prepare_desktop_part_step(expected, id, worker)?;
        inspect()
    }

    /// @brief 개정과 봉인 원본을 확인하고 프로젝트 잠금을 이동하지 않는 검토 작업을 만든다.
    /// @details 호출자는 결과의 개정과 물체 ID가 여전히 선택한 대상과 일치할 때만 표시한다.
    pub fn prepare_desktop_part_step(&self, expected: Uuid, id: Uuid, worker: &Path)
        -> Result<impl FnOnce() -> Result<Value> + Send + 'static + use<>>
    {
        self.check_desktop_step(expected)?;
        let (source, bytes) = self.saved_part_step(expected, id)?;
        let worker = worker.to_path_buf();
        Ok(move ||
        {
            let mut report = inspect_source(&worker, &source, &bytes, expected)?;
            report["record_id"] = Value::String(id.to_string());
            Ok(report)
        })
    }
}
