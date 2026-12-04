//! @brief 봉인한 평가에서 후속 세 점과 누적 예산을 읽기 전용으로 검토한다.

use super::circuit_preview::sweep_engine;
use super::preview_input::{SweepInput, fields, identity};
use super::*;

impl Project
{
    /// @brief 다음 요청과 근거를 반환하며 연구 생성이나 실행을 수반하지 않는다.
    pub(crate) fn preview_sweep_refinement(&self, input: &Value) -> Result<Value>
    {
        if !fields(input,&["study_id","rounds","until_target","resume"],&[])
        {
            return Err(Error::Schema("탐색 검토의 연구·횟수·목표 도달·재개 값이 필요합니다."));
        }
        let stop_at_target = input["until_target"].as_bool().ok_or(Error::Schema("목표 도달 종료 여부가 필요합니다."))?;
        let resume = input["resume"].as_bool().ok_or(Error::Schema("중단 연구의 재개 여부가 필요합니다."))?;
        let rounds = input["rounds"].as_u64().filter(|count| (1..=42).contains(count))
            .ok_or(Error::Resource("탐색 횟수는 1~42회여야 합니다."))?;
        let seed = identity(&input["study_id"])?;
        let mut current = self.design_sweep_get(seed,None)?;
        if current["state"] != "completed" || current["specification"]["target_ids"].as_array().is_none_or(Vec::is_empty)
        {
            return Err(Error::Conflict("목표 표본을 계산한 완료 연구를 선택하십시오."));
        }
        let mut budget = current["specification"]["budget"].clone();
        let root_sources = current["specification"]["source_refs"].as_array().expect("봉인한 연구 출처").clone();
        let mut iterations = Vec::new();
        if stop_at_target && self.sweep_targets_met(seed)?
        {
            return Ok(refinement_response(seed,iterations,"sample_targets_met"));
        }

        for round in 1..=rounds
        {
            if budget["max_candidates"].as_u64().unwrap_or(0)<3 || budget["disk_bytes"].as_u64().unwrap_or(0)==0
                || budget["wall_seconds"].as_f64().unwrap_or(0.)<=0.
            {
                return Ok(refinement_response(seed,iterations,"budget_exhausted"));
            }
            let parent = identity(&current["study_id"])?;
            let ranking = self.rank_design_sweep(&json!({"study_id":parent,"suggest_next":true}))?;
            let proposal = &ranking["next_candidate"];
            if proposal["status"] != "proposed"
            {
                let reason = proposal["status"].as_str().ok_or(Error::Integrity("후속 검토의 제안 상태가 없습니다."))?;
                return Ok(refinement_response(seed,iterations,reason));
            }
            let entry = self.design_sweep(parent)?;
            let (definition,document) = self.design_sweep_baseline(parent,entry)?;
            let normalized = SweepInput::parse_circuit(&definition["specification"],&document,&definition["network"]["circuit"])?;
            let mut specification = bracket(&normalized,proposal)?;
            let name = format!("구간 탐색 {round} / {parent}");
            specification["name"] = json!(name);
            let mut sources = root_sources.clone();
            sources.push(json!(format!("TraceWave 탐색 원본 {seed} / 부모 {parent}")));
            sources.extend(proposal["assessment_sha256"].as_array().into_iter().flatten().cloned());
            specification["source_refs"] = json!(sources);
            specification["budget"] = budget.clone();
            specification["budget"]["max_candidates"] = json!(3);
            let mut child = None;
            for sibling in self.design_sweep_list()?["studies"].as_array().into_iter().flatten().filter(|child| child["name"] == name)
            {
                let view = self.design_sweep_get(identity(&sibling["study_id"])?,None)?;
                if view["original_specification"] == specification
                {
                    if child.is_some()
                    {
                        return Err(Error::Conflict("같은 입력의 후속 연구가 여러 개입니다."));
                    }
                    child = Some(view);
                }
            }
            let Some(child) = child else
            {
                if !current["stop_reason"].is_null() || definition["engine_identity"] != sweep_engine()
                {
                    return Err(Error::Version("후속 연구의 원래 계산 근거가 현재 엔진과 다릅니다."));
                }
                if current["source_revision_matches_current"] != true
                {
                    return Err(Error::Conflict("설계가 바뀌었습니다. 원본 개정을 복원한 뒤 탐색을 계속하십시오."));
                }
                let mut create = json!({"expected_revision":proposal["revision_id"],"specification":specification});
                let review = self.preview_design_sweep(&create,None)?;
                if review["counts"]["valid"] != 3 || review["counts"]["duplicates"] != 0
                {
                    return Ok(refinement_response(seed,iterations,"invalid_bracket"));
                }
                create["review_hash"] = review["review_hash"].clone();
                let mut response = refinement_response(seed,iterations,"create");
                response["input"] = create;
                return bounded(response);
            };
            let child_id = identity(&child["study_id"])?;
            let mut record = json!({"study_id":child_id,"parent_id":parent,"assessment_sha256":proposal["assessment_sha256"],
                "axis":proposal["axis"],"midpoint":proposal["text"],"unit":proposal["unit"]});
            if child["state"] != "completed"
            {
                let entered = child["state"].as_str().ok_or(Error::Integrity("후속 연구의 봉인 상태가 없습니다."))?;
                let action = match entered
                {
                    "ready" => "start",
                    "running" | "resuming" | "cancel_requested" => "wait",
                    _ if resume && child["allowed_actions"]["resume"] == true => "resume",
                    _ => entered,
                };
                iterations.push(record);
                let mut response = refinement_response(seed,iterations,action);
                response["input"] = json!({"study_id":child_id});
                if !matches!(action,"start" | "wait")
                {
                    response["details"] = self.refinement_stop_details(child_id,&child)?;
                }
                return bounded(response);
            }
            record["state"] = child["state"].clone();
            record["usage"] = child["budget_usage"].clone();
            iterations.push(record);
            if child["counts"]["completed"] != 3
            {
                let mut response = refinement_response(seed,iterations,"incomplete_bracket");
                response["details"] = self.refinement_stop_details(child_id,&child)?;
                return bounded(response);
            }
            if stop_at_target && self.sweep_targets_met(child_id)?
            {
                return bounded(refinement_response(seed,iterations,"sample_targets_met"));
            }
            let count = child["counts"]["total"].as_u64().unwrap_or(0);
            budget["max_candidates"] = json!(budget["max_candidates"].as_u64().unwrap_or(0).saturating_sub(count));
            for (key,used) in [("disk_bytes","disk_bytes"),("max_native_solves","native_solves")]
            {
                budget[key] = json!(budget[key].as_u64().unwrap_or(0).saturating_sub(child["budget_usage"][used].as_u64().unwrap_or(0)));
            }
            budget["wall_seconds"] = json!(budget["wall_seconds"].as_f64().unwrap_or(0.)-child["budget_usage"]["wall_seconds"].as_f64().unwrap_or(0.));
            current = child;
        }
        bounded(refinement_response(seed,iterations,"round_limit"))
    }

    fn sweep_targets_met(&self, study: Uuid) -> Result<bool>
    {
        let report = self.rank_design_sweep(&json!({"study_id":study}))?;
        Ok(report["items"].as_array().into_iter().flatten().any(|row| {
            row["target_scores"].as_array().is_some_and(|scores| !scores.is_empty() && scores.iter().all(|score| *score==1.))
        }))
    }

    fn refinement_stop_details(&self, id: Uuid, child: &Value) -> Result<Value>
    {
        let progress = self.design_sweep_progress(id)?;
        let mut diagnostics = Vec::new();
        let count = child["counts"]["total"].as_u64().unwrap_or(0) as usize;
        let result = self.design_sweep_page(id,0,count)?;
        for candidate in result["candidates"].as_array().into_iter().flatten().filter(|candidate| candidate["state"] != "completed")
        {
            if let Some(last) = candidate["diagnostics"].as_array().into_iter().flatten().rev().find(|item| item["severity"] == "blocking")
            {
                let inputs = candidate["values"].as_array().into_iter().flatten().map(|value| {
                    json!({"name":value["name"],"text":value["text"],"unit":value["unit"]})
                }).collect::<Vec<_>>();
                diagnostics.push(json!({"ordinal":candidate["ordinal"],"code":last["code"],"message":last["message_ko"],"inputs":inputs}));
            }
        }
        let message = progress["recorded_stop_reason"].as_str().or_else(|| progress["message"].as_str());
        Ok(json!({"study_id":id,"counts":child["counts"],"message":message,"candidate_errors":diagnostics}))
    }
}

fn refinement_response(seed: Uuid, iterations: Vec<Value>, reason: &str) -> Value
{
    json!({"seed_study_id":seed,"iterations":iterations,"stop_reason":reason})
}

fn bracket(input: &SweepInput, proposal: &Value) -> Result<Value>
{
    let mut draft = proposal["specification"].clone();
    let axes = input.normalized["variables"].as_array().expect("검토한 스윕 축");
    let axis = axes.iter().position(|axis| axis["id"] == proposal["axis"]["id"] && axis["kind"] == proposal["axis"]["kind"])
        .ok_or(Error::Integrity("봉인 후속 제안의 수치 축을 찾을 수 없습니다."))?;
    let values = &axes[axis]["values"];
    let [basis,neighbor] = ["basis_ordinal","neighbor_ordinal"].map(|key| proposal[key].as_u64().map(|ordinal| ordinal as usize));
    let (basis,neighbor) = basis.zip(neighbor).filter(|(a,b)| *a < input.count && *b < input.count)
        .ok_or(Error::Integrity("제안의 원래 인접 후보 순번이 다릅니다."))?;
    let end_a = &values[input.indices(basis)[axis]];
    let end_b = &values[input.indices(neighbor)[axis]];
    let mid = &draft["variables"][axis]["values"][0];
    let mut points = [end_a.clone(),mid.clone(),end_b.clone()];
    points.sort_by(|a,b| a["value_si"].as_f64().expect("검토한 수치 축").total_cmp(&b["value_si"].as_f64().expect("검토한 수치 축")));
    draft["variables"][axis]["values"] = json!(points);
    Ok(draft)
}
