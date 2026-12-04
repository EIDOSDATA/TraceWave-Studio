//! @brief 공개 결과 표시를 봉인된 개정 또는 네이티브 실행에 고정한다.

use super::*;
use super::network_page::NetworkPage;

struct ResultSource
{
    document: Value,
    dataset: Value,
    record: Value,
    artifact: Value,
    label: Value,
    document_role: &'static str,
    computation: Value,
    completion_time: Value,
    assessments: Vec<Value>,
}

pub(crate) enum PinnedResultQuery<'a>
{
    Page {channel: [usize; 2], offset: usize, limit: usize},
    Marker {channel: [usize; 2], frequency_hz: f64},
    Smith {port: usize, chart: &'a str, offset: usize, limit: usize},
}

impl Project
{
    /// @brief 최초 선택의 원본 해시와 후속 페이지에서 제시할 식별자를 반환한다.
    pub(crate) fn describe_result(&self, source: &Value) -> Result<Value>
    {
        let result = self.result_source(source)?;
        let mut revision = revision_info(&result.document)?;
        let pin = result.pin(source, self.id(), &revision)?;
        revision["label"] = json!(format!("{} ({})", revision["name"].as_str().unwrap_or_default(),
            revision["modified_at"].as_str().unwrap_or_default()));
        let table = NetworkPage::decode(&result.dataset)?;
        let current = self.head();
        let is_current = revision["id"] == json!(current);
        let recorded = result.document_role == "calculation_snapshot";
        bounded_result(json!({"profile":"rfad.result-view/0.1","source":source,"pin":pin,"label":result.label,
            "source_revision":revision,"current_revision_id":current,"source_document_role":result.document_role,
            "is_current_design":is_current,"stale_reasons":if is_current {vec![]} else {vec!["design_revision_differs"]},
            "descriptor":table.descriptor(&result.dataset),"reference_scope":result.dataset["conditions"]["reference_scope"],
            "source_time":result.completion_time,"source_time_kind":recorded.then_some("calculation_completed"),
            "states":{"computation":result.computation,"numerical":"not_established","physics":"not_established",
                "manufacturing":"unknown","measurement":"unknown"},
            "numerical_details":{"formal_convergence":"not_established","solver_assessment":null,"termination":null,
                "candidate_state":null,"candidate_outcome":null,"status":if recorded {"not_recorded"} else {"not_assessed"},
                "reason":"봉인된 표본입니다. 물리 정확도와 격자 독립 수렴은 별도 검증이 필요합니다."},
            "available_views":{"network":true,"smith":table.is_s(),"metrics":false,"radiation":false,"field":false},
            "radiation_targets":[],"available_exports":[],"source_refs":result.dataset["source_refs"],
            "view_reasons":{"physics":"계산 또는 가져온 자료의 표시이며 독립 물리 검증은 별도입니다."},
            "historical_assessments":result.assessments,"calculated_ordinal":null,"selection_values":[],
        }))
    }

    /// @brief 고정한 원시 복소 행렬에서 페이지, 정확 주파수 또는 Smith 표시를 읽는다.
    pub(crate) fn read_pinned_result(&self, source: &Value, pin: &Value, query: PinnedResultQuery<'_>) -> Result<Value>
    {
        let result = self.result_source(source)?;
        if *pin != result.pin(source, self.id(), &revision_info(&result.document)?)?
        {
            return Err(Error::Integrity("선택한 결과 원본의 고정 식별자가 바뀌었습니다."));
        }
        let table = NetworkPage::decode(&result.dataset)?;
        let (profile, mut payload) = match query
        {
            PinnedResultQuery::Page {channel, offset, limit} =>
                ("rfad.page-view/0.1", json!({"page":table.page(channel, offset, limit)?})),
            PinnedResultQuery::Marker {channel, frequency_hz} => ("rfad.marker-view/0.1", table.marker(channel, frequency_hz)?),
            PinnedResultQuery::Smith {port, chart, offset, limit} => ("rfad.smith-view/0.1", table.smith(port, chart, offset, limit)?),
        };
        payload["profile"] = json!(profile);
        payload["source"] = source.clone();
        payload["pin"] = pin.clone();
        bounded_result(payload)
    }

    fn result_source(&self, source: &Value) -> Result<ResultSource>
    {
        if source["kind"] == "solver"
        {
            let id: Uuid = serde_json::from_value(source["artifact_id"].clone())?;
            let job = self.completed_solver_job(id)?;
            let event = job.events.last().ok_or(Error::Integrity("완료 해석의 게시 이벤트가 없습니다."))?;
            let operation = &event["operation_result"];
            let dataset = self.verified_solver_dataset(job, operation)?;
            let document = self.frozen_source(&operation["snapshot"])?;
            return Ok(ResultSource {document, dataset, record:operation.clone(), artifact:operation["normalized_result"].clone(),
                label:json!(format!("openEMS {id}")),document_role:"calculation_snapshot",computation:json!("completed"),
                completion_time:event["timestamp"].clone(),assessments:Vec::new()});
        }
        let revision: Uuid = serde_json::from_value(source["revision_id"].clone())?;
        if !self.state.revisions.contains_key(&revision)
        {
            return Err(Error::MissingArtifact("보존된 결과 개정을 찾을 수 없습니다."));
        }
        let snapshot: Option<Uuid> = serde_json::from_value(source["snapshot_id"].clone())?;
        let document = if let Some(id) = snapshot
        {
            let stored = self.registered_snapshot(id)?.ok_or(Error::MissingArtifact("보존된 결과 스냅샷을 찾을 수 없습니다."))?;
            if stored["revision_id"] != json!(revision)
            {
                return Err(Error::Conflict("선택한 스냅샷의 개정이 결과 원본과 다릅니다."));
            }
            self.frozen_source(&stored)?
        }
        else
        {
            self.read_revision(revision)?
        };
        let library = &document["extensions"]["rfad.network-library"];
        let entry = library["datasets"].as_array().and_then(|items| items.iter().find(|entry| entry["id"] == source["dataset_id"]))
            .ok_or(Error::Conflict("선택한 개정에 등록된 복소 자료가 없습니다."))?;
        if entry["kind"] == "solver"
        {
            return Err(Error::Unsupported("기존 해석을 투영한 라이브러리 결과는 원래 계산 기록과의 연결이 필요합니다."));
        }
        let bytes = self.read_artifact_reference(&entry["dataset"], 4 * 1024 * 1024).map_err(|error| match error
        {
            Error::Io(error) if error.kind() == std::io::ErrorKind::NotFound => Error::MissingArtifact("봉인된 복소 자료 파일이 없습니다."),
            error => error,
        })?;
        let dataset = serde_json::from_slice(&bytes)?;
        if canonical_bytes(&dataset)? != bytes
        {
            return Err(Error::Integrity("봉인한 복소 자료의 정규 바이트가 다릅니다."));
        }
        let assessments = library["assessments"].as_array().into_iter().flatten()
            .filter(|assessment| assessment["dataset_id"] == entry["id"]).cloned().collect();
        Ok(ResultSource {label:entry["name"].clone(),document_role:"library_anchor",computation:entry["kind"].clone(),
            artifact:entry["dataset"].clone(),record:json!({"entry":entry,"revision_hash":canonical_hash(&document)?}),
            document,dataset,completion_time:Value::Null,assessments})
    }
}

impl ResultSource
{
    fn pin(&self, source: &Value, project_id: Uuid, revision: &Value) -> Result<Value>
    {
        Ok(json!({"identity_hash":canonical_hash(&json!({"source":source,"project_id":project_id,"source_revision":revision,
            "source_record":self.record,"dataset_artifact":self.artifact}))?,"dataset_sha256":canonical_hash(&self.dataset)?}))
    }
}

fn revision_info(document: &Value) -> Result<Value>
{
    let metadata = &document["metadata"];
    let name = metadata["name"].as_str().ok_or(Error::Integrity("결과 개정의 이름이 없습니다."))?;
    let modified = metadata["modified_at"].as_str().ok_or(Error::Integrity("결과 개정의 수정 시각이 없습니다."))?;
    Ok(json!({"id":document["revision_id"],"hash":canonical_hash(document)?,"name":name,
        "label":format!("{name} / {modified}"),"modified_at":modified}))
}

fn bounded_result(value: Value) -> Result<Value>
{
    if canonical_bytes(&value)?.len() > 256 * 1024
    {
        return Err(Error::Resource("결과 응답이 공개 상한인 256 KiB를 초과했습니다."));
    }
    Ok(value)
}
