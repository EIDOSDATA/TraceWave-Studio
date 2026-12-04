//! @brief 파생 설계의 해석 원문을 사용자 편집 이력과 독립적으로 고정한다.

use super::*;
use super::grid_preview::reconstructed_grid_source;
use super::storage::SweepKind;
use crate::project::network_import::reference;

impl Project
{
    /// @brief 봉인한 후보 수량, 기준 개정과 일치하는 파생 스냅샷 참조를 만든다.
    pub(super) fn grid_solver_snapshot(&self, study: Uuid, ordinal: usize, base: &Value, document: &Value) -> Result<Value>
    {
        let revision = document["revision_id"].clone();
        let id = Uuid::new_v5(&study,format!("grid-snapshot:{ordinal}").as_bytes());
        let path = format!("{}/sweeps/{study}/candidates/{ordinal}/source.json",self.api_path()?);
        let raw = canonical_bytes(document)?;
        Ok(json!({"snapshot_id":id,"project_id":self.id(),"revision_id":revision,"schema_version":document["schema_version"],
            "canonical_version":"rfad.canonical/1.0","content_hash":canonical_hash(document)?,"sealed_at":base["sealed_at"],
            "description":format!("설계 스윕 파생 후보 {}",ordinal+1),"artifact":reference(&path,&raw),
            "validation_state":"not_evaluated","grid_candidate":{"study_id":study,"ordinal":ordinal}}))
    }

    /// @brief 스윕이 고정한 원본과 리터럴·파생 수량에서 만든 해석 스냅샷인지 다시 확인한다.
    pub(in crate::project) fn frozen_grid_source(&self, snapshot: &Value) -> Result<Value>
    {
        let grid = &snapshot["grid_candidate"];
        if !super::preview_input::fields(grid,&["study_id","ordinal"],&[])
        {
            return Err(Error::Integrity("스윕의 파생 스냅샷 위치가 다릅니다."));
        }
        let study = super::preview_input::identity(&grid["study_id"])?;
        let entry = self.design_sweep(study)?;
        if entry.kind != SweepKind::GridSweep
        {
            return Err(Error::Integrity("파생 스냅샷이 설계 스윕 등록과 다릅니다."));
        }
        let ordinal = grid["ordinal"].as_u64().filter(|ordinal| *ordinal < entry.count as u64)
            .ok_or(Error::Integrity("스윕의 파생 스냅샷 순번을 벗어났습니다."))? as usize;
        let (definition,base) = self.design_sweep_baseline(study,entry)?;
        let source = reconstructed_grid_source(&base,&definition["grid_input_rows"][ordinal]["derived"])?;
        let expected = self.grid_solver_snapshot(study,ordinal,&entry.snapshot,&source)?;
        if expected != *snapshot
        {
            return Err(Error::Integrity("파생 설계 스냅샷이 봉인한 수량과 다릅니다."));
        }
        if self.read_artifact_reference(&snapshot["artifact"],MAX_DOCUMENT_BYTES)? != canonical_bytes(&source)?
        {
            return Err(Error::Integrity("파생 설계 스냅샷의 실제 파일이 봉인 원문과 다릅니다."));
        }
        Ok(source)
    }
}
