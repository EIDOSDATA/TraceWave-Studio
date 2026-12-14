//! @brief 공개 결과 표시를 봉인된 개정 또는 네이티브 실행에 고정한다.

use super::*;
use super::network_page::{ComplexComparison, NetworkPage};
use super::result_conditions::{ComparisonSource, condition_differences};
use super::result_radiation::{Options as RadiationOptions, PinnedRadiation};

mod analysis_conditions;
mod matching;
#[cfg(test)]
mod comparison;
mod export;
pub(in crate::project) mod export_files;
mod target_assessment;
pub use export::PreparedResultExport;
pub use target_assessment::TargetAssessmentQuery;
pub(super) use target_assessment::summarize as summarize_target_assessment;

pub(super) struct ResultSource
{
    pub(super) document: Value,
    pub(super) dataset: Value,
    record: Value,
    artifact: Value,
    pub(super) label: Value,
    snapshot: Value,
    document_role: &'static str,
    computation: Value,
    completion_time: Value,
    pub(super) assessments: Vec<Value>,
    sweep: Option<SweepSelection>,
}

struct SweepSelection
{
    candidate: Value,
    calculated_ordinal: usize,
    solver_run: Option<Uuid>,
}

pub(super) struct MeasurementSource
{
    pub source: Value,
    pub pin: Value,
    pub revision: Value,
    pub dataset: Value,
}

pub enum PinnedResultQuery<'a>
{
    Page {channel: [usize; 2], offset: usize, limit: usize},
    Marker {channel: [usize; 2], frequency_hz: f64},
    Smith {port: usize, chart: &'a str, offset: usize, limit: usize},
}

pub enum ComparisonQuery
{
    Conditions {offset: usize, limit: usize},
    Complex(ComplexComparison),
}

pub enum FieldQuery<'a>
{
    Describe,
    Page(&'a Value),
    Flux {frequency_index: usize, surface: &'a Value},
}

impl Project
{
    /// @brief 저장한 라이브러리 자료와 실제 복소 표본 페이지를 같은 원본에서 읽는다.
    pub(crate) fn read_network_dataset(&self, expected: Uuid, id: Uuid, input: &Value) -> Result<Value>
    {
        if expected != self.head()
        {
            return Err(Error::Conflict("현재 설계 개정이 바뀌었습니다. 다시 조회하십시오."));
        }
        let source = self.result_source(&json!({"kind":"network","dataset_id":id,"revision_id":expected,"snapshot_id":null}))?;
        let index = |field| input[field].as_u64().and_then(|index| usize::try_from(index).ok())
            .ok_or(Error::Schema("복소 채널과 페이지에 음이 아닌 정수를 지정하십시오."));
        let table = NetworkPage::decode(&source.dataset)?;
        let page = table.page([index("row")?, index("column")?], index("offset")?, index("limit")?)?;
        bounded_result(json!({"profile":crate::project::NETWORK_IMPORT_PROFILE,"entry":source.record["entry"],
            "descriptor":table.descriptor(&source.dataset),"page":page}))
    }

    /// @brief 현재 개정이 고정한 복소 자료에서 계산 진단의 봉인 페이지를 읽는다.
    pub(crate) fn read_network_diagnostics(&self, expected: Uuid, id: Uuid, input: &Value) -> Result<Value>
    {
        if expected != self.head()
        {
            return Err(Error::Conflict("현재 설계 개정이 바뀌었습니다. 다시 조회하십시오."));
        }
        let source = self.result_source(&json!({"kind":"network","dataset_id":id,"revision_id":expected,"snapshot_id":null}))?;
        self.network_diagnostics_page(&source.record["entry"]["diagnostics"],input)
    }

    /// @brief 과거 개정을 포함한 고정 복소 자료의 봉인 진단을 조회한다.
    pub fn read_pinned_network_diagnostics(&self, source: &Value, pin: &Value, dataset: &Value, input: &Value) -> Result<Value>
    {
        if source["kind"] != "network"
        {
            return Err(Error::Unsupported("봉인한 복소 자료의 계산 진단이 필요합니다."));
        }
        let source = self.pinned_source(source,pin)?;
        if source.artifact != *dataset
        {
            return Err(Error::Integrity("정렬 이력과 진단의 복소 자료 원문 참조가 다릅니다."));
        }
        let entry = &source.record["entry"];
        let page = self.network_diagnostics_page(&entry["diagnostics"], input)?;
        if !entry["circuit_id"].is_null()
        {
            matching::conditions(self, &source)?;
            matching::check_page(&source.dataset, &page)?;
        }
        Ok(page)
    }

    /// @brief 화면이 선택한 복소 자료의 원래 해시와 진단 참조를 읽는다.
    pub fn pinned_network_record(&self, source: &Value, pin: &Value) -> Result<Value>
    {
        if source["kind"] != "network"
        {
            return Err(Error::Unsupported("고정 네트워크 자료가 필요합니다."));
        }
        let result = self.pinned_source(source,pin)?;
        Ok(result.record["entry"].clone())
    }

    /// @brief 선택한 저장 정합 결과에 기록된 원래 결합 조건을 읽는다.
    pub fn desktop_matching_conditions(&self, source: &Value, pin: &Value) -> Result<Value>
    {
        if source["kind"] != "network"
        {
            return Err(Error::Unsupported("저장 정합망의 복소 자료가 필요합니다."));
        }
        let result = self.pinned_source(source,pin)?;
        if result.record["entry"]["circuit_id"].is_null()
        {
            return Err(Error::Conflict("선택한 자료에 결합 회로가 연결되지 않았습니다."));
        }
        matching::conditions(self, &result)
    }

    fn network_diagnostics_page(&self, artifact: &Value, input: &Value) -> Result<Value>
    {
        let diagnosed = if artifact.is_null()
        {
            json!({"schema":"rfad.network-diagnostics/0.1","samples":[]})
        }
        else
        {
            self.measurement_artifact_json(artifact, 8 * 1024 * 1024)?
        };
        let samples = diagnosed["samples"].as_array().filter(|_| diagnosed["schema"] == "rfad.network-diagnostics/0.1")
            .ok_or(Error::Integrity("봉인한 계산 진단의 스키마 또는 표본이 다릅니다."))?;
        let offset = input["offset"].as_u64().and_then(|offset| usize::try_from(offset).ok()).filter(|offset| *offset <= samples.len())
            .ok_or(Error::Schema("계산 진단 조회의 시작 순번이 유효하지 않습니다."))?;
        let limit = input["limit"].as_u64().filter(|limit| (1..=32).contains(limit))
            .ok_or(Error::Schema("계산 진단 조회에 1~32개 크기를 지정하십시오."))? as usize;
        let end = (offset + limit).min(samples.len());
        bounded_result(json!({"profile":crate::project::NETWORK_IMPORT_PROFILE,"diagnostics":&samples[offset..end],"offset":offset,
            "total":samples.len(),"next_offset":(end < samples.len()).then_some(end),"artifact":artifact}))
    }

    /// @brief 최초 선택의 원본 해시와 후속 페이지에서 제시할 식별자를 반환한다.
    pub fn describe_result(&self, source: &Value) -> Result<Value>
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
        let (label,calculated_ordinal) = if source["kind"] == "solver"
        {
            let (label,ordinal) = self.result_solver_label(serde_json::from_value(source["artifact_id"].clone())?)?;
            (label,Some(ordinal))
        }
        else
        {
            (result.label.clone(),result.sweep.as_ref().map(|sweep| sweep.calculated_ordinal))
        };
        let producer = result.producer(source)?;
        let (field_available,metrics_available) = producer.map(|run| self.solver_recordings(run)).transpose()?.unwrap_or((false,false));
        let candidate = result.sweep.as_ref().map(|sweep| &sweep.candidate).unwrap_or(&Value::Null);
        bounded_result(json!({"profile":"rfad.result-view/0.1","source":source,"pin":pin,"label":label,
            "source_revision":revision,"current_revision_id":current,"source_document_role":result.document_role,
            "is_current_design":is_current,"stale_reasons":if is_current {vec![]} else {vec!["design_revision_differs"]},
            "descriptor":table.descriptor(&result.dataset),"reference_scope":result.dataset["conditions"]["reference_scope"],
            "source_time":result.completion_time,"source_time_kind":recorded.then_some("calculation_completed"),
            "states":result.states(),
            "numerical_details":{"formal_convergence":"not_established","solver_assessment":null,"termination":null,
                "candidate_state":candidate["state"],"candidate_outcome":candidate["outcome"],"status":if recorded {"not_recorded"} else {"not_assessed"},
                "reason":"봉인된 표본입니다. 물리 정확도와 격자 독립 수렴은 별도 검증이 필요합니다."},
            "available_views":{"network":true,"smith":table.is_s(),"metrics":metrics_available,"radiation":metrics_available,"field":field_available},
            "radiation_targets":if metrics_available {super::result_radiation::targets(&result.document)} else {vec![]},
            "available_exports":export::available_formats(&result, &table),"source_refs":result.dataset["source_refs"],
            "view_reasons":{"physics":"계산 또는 가져온 자료의 표시이며 독립 물리 검증은 별도입니다."},
            "historical_assessments":result.assessments,"calculated_ordinal":calculated_ordinal,"selection_values":result.selection_values(),
        }))
    }

    /// @brief 원래 계산 스냅샷에서 편파, 표본 및 선택한 관측 목표를 읽는다.
    pub fn read_pinned_radiation(&self, source: &Value, pin: &Value, request: &Value) -> Result<Value>
    {
        let options = RadiationOptions::read(request)?;
        let result = self.pinned_source(source,pin)?;
        let id = result.producer(source)?.ok_or(Error::Unsupported("이 자료에는 같은 계산의 방사 전계가 없습니다."))?;
        let evidence = self.solver_radiation_evidence(id)?;
        let selection = PinnedRadiation {source,pin,snapshot:&result.snapshot,document:&result.document,states:result.states(),
            network:&result.dataset,observations:evidence.observations,reference:evidence.reference,recording:evidence.recording};
        bounded_result(super::result_radiation::page(selection,options,request.get("target_id"))?)
    }

    /// @brief 표시 그래프에 필요한 직접 표본을 하나의 원거리장 봉인에서 읽는다.
    pub fn read_pinned_radiation_pattern(&self, source: &Value, pin: &Value, frequency: usize,
        observable: RadiationObservable) -> Result<RadiationPattern>
    {
        let result = self.pinned_source(source,pin)?;
        let id = result.producer(source)?.ok_or(Error::Unsupported("이 자료에는 같은 계산의 방사 전계가 없습니다."))?;
        let evidence = self.solver_radiation_evidence(id)?;
        super::result_radiation::from_observations(evidence.observations, frequency, observable)
    }

    /// @brief 원본과 고정 식별자를 확인한 다음 기록된 주파수의 전력·효율 표시를 반환한다.
    pub fn read_pinned_metrics(&self, source: &Value, pin: &Value) -> Result<Value>
    {
        let result = self.pinned_source(source,pin)?;
        let radiation = result.producer(source)?.map(|id| self.solver_power_metrics(id)).transpose()?.flatten();
        bounded_result(super::result_metrics::view(source,pin,result.states(), &result.dataset["conditions"]["reference_scope"],radiation)?)
    }

    /// @brief 선택한 원래 실행에 고정된 내부 필드의 설명, 단면 또는 면 적분을 반환한다.
    pub fn read_pinned_fields(&self, source: &Value, pin: &Value, query: FieldQuery<'_>) -> Result<Value>
    {
        let result = self.pinned_source(source,pin)?;
        let flux = matches!(query, FieldQuery::Flux {..});
        let mut payload = if let Some(run) = result.producer(source)?
        {
            self.solver_fields(run,query)?
        }
        else
        {
            match query
            {
                FieldQuery::Describe => super::solver_view::unavailable_field(),
                FieldQuery::Page(_) => return Err(Error::MissingArtifact("가져온 복소 회로망 자료에는 내부 필드가 없습니다.")),
                FieldQuery::Flux {..} => return Err(Error::Unsupported("면 적분에는 봉인된 복소 E/H 체적이 필요합니다.")),
            }
        };
        if !flux
        {
            payload["profile"] = json!("rfad.result-field/0.1");
        }
        payload["source"] = source.clone();
        payload["pin"] = pin.clone();
        bounded_result(payload)
    }

    /// @brief 고정한 원시 복소 행렬에서 페이지, 정확 주파수 또는 Smith 표시를 읽는다.
    pub fn read_pinned_result(&self, source: &Value, pin: &Value, query: PinnedResultQuery<'_>) -> Result<Value>
    {
        let result = self.pinned_source(source, pin)?;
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

    /// @brief 고정한 원본 하나를 검증하고 한 채널의 실제 주파수와 화면용 크기를 읽는다.
    /// @param source 원본을 지정하는 자료 식별자다.
    /// @param pin 최초 조회에서 받은 원본과 자료의 고정 해시다.
    /// @param channel 0부터 시작하는 출력 및 입력 포트 순서다.
    /// @return 원본의 1~1,001개 표본을 순서대로 반환하며 크기가 없는 지점도 주파수를 보존한다.
    pub fn pinned_magnitude_curve(&self, source: &Value, pin: &Value, channel: [usize; 2]) -> Result<Vec<(f64, Option<f64>)>>
    {
        let result = self.pinned_source(source, pin)?;
        NetworkPage::decode(&result.dataset)?.magnitude_curve(channel)
    }

    /// @brief 양쪽 원본과 그때의 조건을 검증한 뒤 읽기 전용 비교를 반환한다.
    pub fn compare_results(&self, left: &Value, right: &Value, query: ComparisonQuery) -> Result<Value>
    {
        self.compare_result_data(left, right, query, false).map(|(result, _)| result)
    }

    /// @brief 공통 축에 표시할 원래 표본과 복소 차이를 동일 비교에서 읽는다.
    pub fn compare_result_plot(&self, left: &Value, right: &Value, query: ComplexComparison) -> Result<(Value, Vec<ComparisonPoint>)>
    {
        self.compare_result_data(left, right, ComparisonQuery::Complex(query), true)
    }

    fn compare_result_data(&self, left: &Value, right: &Value, query: ComparisonQuery, plot: bool)
        -> Result<(Value, Vec<ComparisonPoint>)>
    {
        let a = self.pinned_source(&left["source"], &left["pin"])?;
        let b = self.pinned_source(&right["source"], &right["pin"])?;
        let a_table = NetworkPage::decode(&a.dataset)?;
        let b_table = NetworkPage::decode(&b.dataset)?;
        let a_revision = revision_info(&a.document)?;
        let b_revision = revision_info(&b.document)?;
        let conditions = condition_differences([
            ComparisonSource {document:&a.document,dataset:&a.dataset,revision:&a_revision},
            ComparisonSource {document:&b.document,dataset:&b.dataset,revision:&b_revision},
        ]);
        let total = conditions.len();
        let mut trace = Vec::new();
        let mut result = match query
        {
            ComparisonQuery::Conditions {offset, limit} =>
            {
                if offset >= total || !(1..=32).contains(&limit)
                {
                    return Err(Error::Resource("조건 비교는 유효한 시작 위치와 1~32개 크기가 필요합니다."));
                }
                let end = (offset + limit).min(total);
                json!({"profile":"rfad.result-conditions/0.1","items":&conditions[offset..end],"offset":offset,
                    "total":total,"next_offset":(end < total).then_some(end)})
            }
            ComparisonQuery::Complex(query) =>
            {
                let mut result = a_table.compare(&b_table, [&a.dataset["reference_planes"], &b.dataset["reference_planes"]], &query)?;
                if plot
                {
                    trace = a_table.comparison_trace(&b_table, &result, &query);
                }
                result["profile"] = json!("rfad.result-comparison/0.1");
                result["condition_differences"] = json!(&conditions[..total.min(32)]);
                result["condition_count"] = json!(total);
                result["condition_next_offset"] = json!((total > 32).then_some(32));
                result["historical_assessments"] = json!({"left":a.assessments,"right":b.assessments});
                result
            }
        };
        result["left"] = left.clone();
        result["right"] = right.clone();
        Ok((bounded_result(result)?, trace))
    }

    pub(super) fn pinned_source(&self, source: &Value, pin: &Value) -> Result<ResultSource>
    {
        let result = self.result_source(source)?;
        if *pin != result.pin(source, self.id(), &revision_info(&result.document)?)?
        {
            return Err(Error::Integrity("선택한 결과 원본의 고정 식별자가 바뀌었습니다."));
        }
        Ok(result)
    }

    /// @brief 시료 기록에 고정한 결과와 관련 원문 파일을 실제 보존 개정에서 검증한다.
    pub(super) fn measurement_source(&self, anchor: &Value, original: Uuid) -> Result<MeasurementSource>
    {
        let source;
        let result = match anchor["kind"].as_str()
        {
            Some("network_artifact") =>
            {
                if anchor["project_id"] != json!(self.id())
                {
                    return Err(Error::Conflict("측정 원본의 소유 프로젝트가 다릅니다."));
                }
                source = json!({"kind":"network","dataset_id":anchor["dataset_id"],"revision_id":original,"snapshot_id":null});
                let document = self.read_revision(original)?;
                let entry = document["extensions"]["rfad.network-library"]["datasets"].as_array().into_iter().flatten()
                    .find(|entry| entry["id"] == anchor["dataset_id"])
                    .ok_or(Error::Integrity("측정 원본이 기록을 보유한 개정에 없습니다."))?;
                if anchor["normalized_hdf5"].is_null()
                    || ["dataset", "raw", "normalized_hdf5"].iter().any(|key| entry[*key] != anchor[*key])
                {
                    return Err(Error::Integrity("측정 원본의 자료 참조가 기록을 보유한 개정과 다릅니다."));
                }
                self.verify_measurement_network_files(entry)?;
                self.result_source(&source)?
            }
            Some("pinned_result") =>
            {
                source = anchor["source"].clone();
                let result = self.pinned_source(&source, &anchor["pin"])?;
                if let Some(entry) = result.record.get("entry")
                {
                    self.verify_measurement_network_files(entry)?;
                }
                result
            }
            _ => return Err(Error::Unsupported("지원하지 않는 측정 원본 anchor입니다.")),
        };
        let revision = revision_info(&result.document)?;
        let pin = result.pin(&source, self.id(), &revision)?;
        Ok(MeasurementSource {source, pin, revision, dataset:result.dataset})
    }

    fn verify_measurement_network_files(&self, entry: &Value) -> Result<()>
    {
        let raw_limit = if super::network_import::is_native_projection(entry) {8 * 1024 * 1024} else {512 * 1024};
        for (key, limit) in [("dataset", 4 * 1024 * 1024), ("raw", raw_limit), ("normalized_hdf5", 8 * 1024 * 1024)]
        {
            if key == "dataset" || !entry[key].is_null()
            {
                self.measurement_artifact(&entry[key], limit)?;
            }
        }
        Ok(())
    }

    fn result_source(&self, source: &Value) -> Result<ResultSource>
    {
        if source["kind"] == "sweep"
        {
            let id: Uuid = serde_json::from_value(source["study_id"].clone())?;
            let index = source["index"].as_u64().filter(|index| *index < 128)
                .ok_or(Error::Schema("연구 후보의 순번은 0~127입니다."))? as usize;
            let evidence = self.sweep_evidence(id,index)?;
            let role = if evidence.solver_run.is_some()
            {
                "calculation_snapshot"
            }
            else
            {
                "study_baseline"
            };
            let completion_time = evidence.solver_run.map(|id| self.completed_solver_job(id).map(|job| {
                job.events.last().map(|event| event["timestamp"].clone()).unwrap_or(Value::Null)
            })).transpose()?.unwrap_or(Value::Null);
            return Ok(ResultSource {document:evidence.document,dataset:evidence.dataset,record:evidence.record,artifact:evidence.artifact,
                snapshot:evidence.snapshot,label:evidence.label,document_role:role,computation:evidence.candidate["state"].clone(),
                completion_time,assessments:evidence.assessments,
                sweep:Some(SweepSelection {candidate:evidence.candidate,calculated_ordinal:evidence.calculated_ordinal,solver_run:evidence.solver_run})});
        }
        if source["kind"] == "solver"
        {
            let id: Uuid = serde_json::from_value(source["artifact_id"].clone())?;
            let job = self.completed_solver_job(id)?;
            let event = job.events.last().ok_or(Error::Integrity("완료 해석의 게시 이벤트가 없습니다."))?;
            let operation = &event["operation_result"];
            let dataset = self.verified_solver_dataset(job, operation)?;
            let document = self.frozen_source(&operation["snapshot"])?;
            return Ok(ResultSource {document, dataset, record:operation.clone(), artifact:operation["normalized_result"].clone(),
                snapshot:operation["snapshot"].clone(),
                label:json!(format!("openEMS {id}")),document_role:"calculation_snapshot",computation:json!("completed"),
                completion_time:event["timestamp"].clone(),assessments:Vec::new(),sweep:None});
        }
        let revision: Uuid = serde_json::from_value(source["revision_id"].clone())?;
        if !self.state.revisions.contains_key(&revision)
        {
            return Err(Error::MissingArtifact("보존된 결과 개정을 찾을 수 없습니다."));
        }
        let snapshot: Option<Uuid> = serde_json::from_value(source["snapshot_id"].clone())?;
        let (document, snapshot) = if let Some(id) = snapshot
        {
            let stored = self.registered_snapshot(id)?.ok_or(Error::MissingArtifact("보존된 결과 스냅샷을 찾을 수 없습니다."))?;
            if stored["revision_id"] != json!(revision)
            {
                return Err(Error::Conflict("선택한 스냅샷의 개정이 결과 원본과 다릅니다."));
            }
            (self.frozen_source(&stored)?, stored)
        }
        else
        {
            (self.read_revision(revision)?, Value::Null)
        };
        let library = &document["extensions"]["rfad.network-library"];
        let entry = library["datasets"].as_array().and_then(|items| items.iter().find(|entry| entry["id"] == source["dataset_id"]))
            .ok_or(Error::Conflict("선택한 개정에 등록된 복소 자료가 없습니다."))?;
        let projection = super::network_import::is_native_projection(entry);
        if entry["kind"] == "solver" && !projection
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
        if projection
        {
            self.verify_native_solver_projection(entry,&dataset)?;
        }
        let assessments = library["assessments"].as_array().into_iter().flatten()
            .filter(|assessment| assessment["dataset_id"] == entry["id"]).cloned().collect();
        Ok(ResultSource {label:entry["name"].clone(),document_role:"library_anchor",computation:entry["kind"].clone(),
            artifact:entry["dataset"].clone(),record:json!({"entry":entry,"revision_hash":canonical_hash(&document)?}),
            document,dataset,snapshot,completion_time:Value::Null,assessments,sweep:None})
    }
}

impl ResultSource
{
    pub(super) fn producer(&self, source: &Value) -> Result<Option<Uuid>>
    {
        if source["kind"] == "solver"
        {
            return Ok(Some(serde_json::from_value(source["artifact_id"].clone())?));
        }
        Ok(self.sweep.as_ref().and_then(|sweep| sweep.solver_run))
    }

    fn selection_values(&self) -> Vec<Value>
    {
        self.sweep.as_ref().and_then(|sweep| sweep.candidate["values"].as_array()).into_iter().flatten()
            .map(|row| json!({"kind":row["kind"],"id":row["id"],"index":row["index"],"value":row["value"]})).collect()
    }

    pub(super) fn states(&self) -> Value
    {
        json!({"computation":self.computation,"numerical":"not_established","physics":"not_established",
            "manufacturing":"unknown","measurement":"unknown"})
    }

    fn pin(&self, source: &Value, project_id: Uuid, revision: &Value) -> Result<Value>
    {
        Ok(json!({"identity_hash":canonical_hash(&json!({"source":source,"project_id":project_id,"source_revision":revision,
            "source_record":self.record,"dataset_artifact":self.artifact}))?,"dataset_sha256":canonical_hash(&self.dataset)?}))
    }
}

pub(super) fn revision_info(document: &Value) -> Result<Value>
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
