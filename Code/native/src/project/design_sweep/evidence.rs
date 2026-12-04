//! @brief 공개 결과가 선택한 후보와 실제 최초 계산을 함께 고정한다.

use super::*;
use super::execution::read_result;
use super::preview_input::identity;
use super::storage::SweepKind;

/// @brief 보존 결과와 계산 원본, 표시할 선택 입력의 공통 DTO 재료다.
pub(in crate::project) struct SweepEvidence
{
    pub document: Value,
    pub snapshot: Value,
    pub dataset: Value,
    pub artifact: Value,
    pub record: Value,
    pub label: Value,
    pub candidate: Value,
    pub calculated_ordinal: usize,
    pub assessments: Vec<Value>,
    pub solver_run: Option<Uuid>,
}

impl Project
{
    /// @brief 선택 후보와 재사용 원본을 해시 검사하되 계산을 다시 수행하지 않는다.
    pub(in crate::project) fn sweep_evidence(&self, id: Uuid, index: usize) -> Result<SweepEvidence>
    {
        let entry = self.state.design_sweeps.get(&id).ok_or(Error::MissingArtifact("보존된 연구를 찾을 수 없습니다."))?;
        let (definition,base) = self.design_sweep_baseline(id,entry)?;
        let candidate = self.read_sweep_record(id,entry,index)?.filter(|row| row["state"] == "completed")
            .ok_or(Error::MissingArtifact("이 후보에 보존된 복소 결과가 없습니다."))?;
        let actual = self.original_sweep_calculation(id,entry,index,&candidate)?;
        let artifact = candidate["results"]["dataset"].clone();
        let dataset = read_result(self,id,&artifact)?;
        if actual["results"]["dataset"] != artifact && read_result(self,id,&actual["results"]["dataset"])? != dataset
        {
            return Err(Error::Integrity("재사용한 연구 결과의 복소 원문이 다릅니다."));
        }
        let (document,snapshot,solver_run) = if entry.kind == SweepKind::CircuitSweep
        {
            (base,entry.snapshot.clone(),None)
        }
        else
        {
            let diagnostics = read_result(self,id,&actual["results"]["diagnostics"])?;
            let run = identity(&diagnostics["raw_artifact_id"])?;
            let job = self.completed_solver_job(run)?;
            let operation = &job.events.last().ok_or(Error::Integrity("완료 후보의 실행 결과가 없습니다."))?["operation_result"];
            if operation["snapshot"] != actual["snapshot"] || self.verified_solver_dataset(job,operation)? != dataset
            {
                return Err(Error::Integrity("선택한 후보의 원문과 실제 계산 결과 참조가 다릅니다."));
            }
            let snapshot = actual["snapshot"].clone();
            (self.frozen_source(&snapshot)?,snapshot,Some(run))
        };
        let saved = read_result(self,id,&candidate["results"]["assessment"])?;
        if saved["schema"] != "rfad.sweep-assessments/0.1"
        {
            return Err(Error::Version("후보 평가 원문의 버전을 지원하지 않습니다."));
        }
        let mut assessments = saved["assessments"].as_array().ok_or(Error::Integrity("봉인 후보의 평가 목록이 없습니다."))?.clone();
        for row in &mut assessments
        {
            crate::project::result_pages::summarize_target_assessment(row)?;
        }
        let name = definition["specification"]["name"].as_str().ok_or(Error::Integrity("연구의 원래 이름이 없습니다."))?;
        let record = &entry.run.records[&index];
        let ordinal = actual["ordinal"].as_u64().ok_or(Error::Integrity("실제 계산한 후보의 순번이 없습니다."))? as usize;
        Ok(SweepEvidence {document,snapshot,dataset,artifact,record:json!({"definition":entry.definition,"candidate":record.artifact}),
            label:json!(format!("{name}, 후보 {}",index+1)),candidate,calculated_ordinal:ordinal,assessments,solver_run})
    }

    /// @brief 완료·실패·대기 순서를 살리고 복소 결과가 있는 후보만 선택 가능하게 표시한다.
    pub(in crate::project) fn sweep_catalog_rows(&self, id: Uuid) -> Result<Vec<Value>>
    {
        let entry = self.design_sweep(id)?;
        let (definition,_) = self.design_sweep_baseline(id,entry)?;
        let name = definition["specification"]["name"].as_str().ok_or(Error::Integrity("연구의 원래 이름이 없습니다."))?;
        Ok((0..entry.count).map(|index| {
            let stored = entry.run.records.get(&index);
            let state = match stored
            {
                Some(record) => json!(record.outcome),
                None => json!("planned"),
            };
            json!({"source":{"kind":"sweep","study_id":id,"index":index},"label":format!("{name}, 후보 {}",index+1),
                "source_kind":"sweep","source_revision_id":entry.snapshot["revision_id"],"source_time":null,
                "result_state":state,"has_dataset":state == "completed","reference":stored.map(|record| &record.artifact)})
        }).collect())
    }
}
