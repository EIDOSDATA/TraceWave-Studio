//! @brief 저장한 외부 회로 스윕의 후보와 원래 계산 명세를 조회한다.

use super::circuit_preview::{PAGE_SIZE, physical_model, planned_circuit_row};
use super::execution::read_result;
use super::preview_input::CircuitSweepInput;
use super::*;
use crate::project::network_page::NetworkPage;
use crate::project::result_pages::summarize_target_assessment;

impl Project
{
    /// @brief 봉인 입력에서 요청한 범위의 후보를 다시 구성한다.
    pub(crate) fn design_sweep_page(&self, id: Uuid, offset: usize, limit: usize) -> Result<Value>
    {
        if !(1..=PAGE_SIZE).contains(&limit)
        {
            return Err(Error::Resource("조회 페이지 크기가 지원 범위를 벗어났습니다."));
        }
        let entry = self.design_sweep(id)?;
        if offset > entry.count
        {
            return Err(Error::Schema("후보 페이지가 범위를 벗어났습니다."));
        }
        let (definition,document) = self.design_sweep_baseline(id,entry)?;
        let circuit = &definition["network"]["circuit"];
        let spec = CircuitSweepInput::parse(&definition["specification"],&document,circuit)?;
        if spec.count != entry.count
        {
            return Err(Error::Integrity("봉인 연구의 후보 개수가 다릅니다."));
        }
        let end = (offset+limit).min(entry.count);
        let model = physical_model(&document)?;
        let rows = (offset..end).map(|ordinal| {
            if let Some(record) = self.read_sweep_record(id,entry,ordinal)?
            {
                return Ok(record);
            }
            planned_circuit_row(&spec,circuit,&document,&model,ordinal).map(|(row,_)| row)
        }).collect::<Result<Vec<_>>>()?;
        bounded(json!({"profile":DESIGN_SWEEP_PROFILE,"study_id":id,"offset":offset,"total":entry.count,
            "next_offset":(end < entry.count).then_some(end),"candidates":rows}))
    }

    /// @brief 완료 후보의 복소 표본과 당시 목표 평가를 봉인된 결과에서 읽는다.
    pub(crate) fn design_sweep_result(&self, id: Uuid, index: usize, offset: usize, limit: usize, channel: [usize;2]) -> Result<Value>
    {
        if !(1..=201).contains(&limit)
        {
            return Err(Error::Resource("조회 페이지 크기가 지원 범위를 벗어났습니다."));
        }
        let entry = self.design_sweep(id)?;
        if index >= entry.count
        {
            return Err(Error::Schema("후보 순번이 연구 범위를 벗어났습니다."));
        }
        let (definition,_) = self.design_sweep_baseline(id,entry)?;
        let candidate = self.read_sweep_record(id,entry,index)?
            .filter(|candidate| candidate["state"] == "completed")
            .ok_or(Error::MissingArtifact("선택한 후보에는 보존된 복소 결과가 없습니다."))?;
        let artifact = &candidate["results"]["dataset"];
        let dataset = read_result(self,id,artifact)?;
        let page = NetworkPage::decode(&dataset)?;
        let saved = read_result(self,id,&candidate["results"]["assessment"])?;
        let mut assessments = saved["assessments"].as_array().ok_or(Error::Integrity("스윕의 목표 평가 목록이 없습니다."))?.clone();
        for assessment in &mut assessments
        {
            summarize_target_assessment(assessment)?;
        }
        let name = definition["specification"]["name"].as_str().ok_or(Error::Integrity("스윕의 원래 이름이 없습니다."))?;
        bounded(json!({"profile":DESIGN_SWEEP_PROFILE,"study_id":id,"index":index,
            "entry":{"id":index.to_string(),"name":format!("{name}, 후보 {}",index+1),"dataset":artifact,"kind":"sweep_candidate"},
            "descriptor":page.descriptor(&dataset),"page":page.page(channel,offset,limit)?,"assessments":assessments,
            "snapshot":entry.snapshot,"candidate":candidate}))
    }

    /// @brief 계산 및 등록을 수행하지 않고 원래 입력의 참조와 재현 방법을 제공한다.
    pub(crate) fn design_sweep_recipe(&self, id: Uuid) -> Result<Value>
    {
        let entry = self.design_sweep(id)?;
        let (definition,document) = self.design_sweep_baseline(id,entry)?;
        let setup = crate::physical_setup::model(&document)?;
        let snapshot = &entry.snapshot;
        let network = &definition["network"];
        let revision = &document["revision_id"];
        let mut recipe = json!({"schema":"rfad.sweep-recipe/0.1","study_id":id,"project_id":self.id(),"design_revision_id":revision,
            "snapshot":{"snapshot_id":snapshot["snapshot_id"],"revision_id":snapshot["revision_id"],"content_hash":snapshot["content_hash"]},
            "definition_sha256":entry.definition["sha256"],"review_sha256":definition["review_hash"],
            "installation_scenario_id":setup["active_scenario_id"],"original_specification":definition["original_specification"],
            "specification":definition["specification"],"candidate_count":definition["candidate_count"],
            "runtime_identity":definition["runtime_identity"],"engine_identity":definition["engine_identity"],
            "calculation_source_sha256":definition["calculation_source"]["sha256"],"network_dataset_sha256":network["dataset"]["sha256"],
            "network_circuit_sha256":canonical_hash(&network["circuit"])?,
            "reproduce":{"method":"sweep.preview","input":{"expected_revision":revision,"specification_key":"original_specification"},
                "source_project_required":true,"automatically_runs":false,
                "saved_study_preview":{"method":"sweep.replay_preview","input":{"study_id":id}}}});
        recipe["recipe_sha256"] = json!(canonical_hash(&recipe)?);
        bounded(recipe)
    }

    /// @brief 현재 엔진에서 당시 후보 검토와 기준·사양·화면에 보인 검토 해시를 대조한다.
    pub(crate) fn design_sweep_replay_preview(&self, id: Uuid) -> Result<Value>
    {
        let entry = self.design_sweep(id)?;
        let (definition,document) = self.design_sweep_baseline(id,entry)?;
        let reproduced = self.prepare_sweep_from_revision(document,&definition["original_specification"])?;
        let review = reproduced.review;
        let checks = json!({"normalized_specification":reproduced.specification==definition["specification"],
            "network_sources":reproduced.network==definition["network"],"candidate_count":review["candidate_count"]==definition["candidate_count"],
            "solver_runtime":definition["runtime_identity"].is_null(),"calculation_engine":reproduced.engine==definition["engine_identity"],
            "review_hash":review["review_hash"]==definition["review_hash"]});
        let matches = checks.as_object().expect("재현 대조 결과").values().all(|value| *value == true);
        Ok(json!({"profile":"rfad.sweep-replay-preview/0.1","study_id":id,"revision_id":entry.snapshot["revision_id"],
            "snapshot_sha256":entry.snapshot["content_hash"],"original_review_hash":definition["review_hash"],
            "replayed_review_hash":review["review_hash"],"checks":checks,"matches":matches,"counts":review["counts"],
            "performed_calculation":false}))
    }
}
