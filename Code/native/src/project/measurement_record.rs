//! @brief 최초 게시 개정의 시료, 교정 원문과 고정한 결과를 읽는다.

use super::measurement_form::{EVIDENCE, SECTIONS, form};
use super::measurement_attachment::MAX_MEASUREMENT_ATTACHMENT_BYTES;
use super::measurement_history::{MEASUREMENT_PROFILE, RESPONSE_LIMIT, registry_entry};
use super::network_page::NetworkPage;
use super::result_conditions::{display, display_number};
use super::result_pages::MeasurementSource;
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};

mod quantity_inputs;

#[cfg(test)]
mod tests;

pub(super) const RECORD_LIMIT: u64 = 64 * 1024;
const ATTACHMENT_LIMIT: u64 = MAX_MEASUREMENT_ATTACHMENT_BYTES as u64;
const EVIDENCE_SECTIONS: &[&str] = &["specimen", "acquisition", "calibration", "fixture", "environment", "uncertainty", "attachments"];
const FIELDS: &[&str] = &["schema", "id", "name", "data_class", "data_anchor", "previous_record_id", "created_at_utc",
    "author", "reason", "source_refs", "uncertainty", "external_processing", "attachments", "extra",
    "specimen", "acquisition", "calibration", "fixture", "environment"];

pub(super) struct OpenedMeasurementRecord
{
    stored: Value,
    source: MeasurementSource,
    context_assessment: Value,
}

impl OpenedMeasurementRecord
{
    pub(super) fn source(&self) -> &MeasurementSource
    {
        &self.source
    }

    pub(super) fn record(&self) -> &Value
    {
        &self.stored["record"]
    }

    pub(super) fn summary(&self) -> Result<Value>
    {
        record_summary(self.record(), &self.source.dataset, &self.context_assessment)
    }

    pub(super) fn assessment(&self) -> &Value
    {
        &self.context_assessment
    }
}

impl Project
{
    /// @brief 게시한 기록에 연결된 첨부를 봉인 순서의 작은 페이지로 제공한다.
    pub fn read_measurement_attachment(&self, id: Uuid, input: &Value) -> Result<Value>
    {
        let offset = input["offset"].as_u64().and_then(|offset| usize::try_from(offset).ok())
            .ok_or(Error::Resource("조회 시작 순번 또는 페이지 크기가 유효하지 않습니다."))?;
        let size = input["limit"].as_u64().filter(|limit| (1..=128 * 1024).contains(limit))
            .ok_or(Error::Resource("조회 시작 순번 또는 페이지 크기가 유효하지 않습니다."))? as usize;
        let published = self.measurement_publications()?;
        let mut attachments = self.measurement_attachments(&published, Some(id))?;
        let mut descriptor = attachments.remove(&id).ok_or(Error::Conflict("현재 프로젝트에 보관한 측정 첨부가 없습니다."))?;
        let raw = self.measurement_artifact(&descriptor["artifact"], ATTACHMENT_LIMIT)?;
        if offset > raw.len()
        {
            return Err(Error::Schema("첨부 조회 시작 위치가 원문 범위를 벗어났습니다."));
        }
        let end = (offset + size).min(raw.len());
        descriptor["profile"] = json!(MEASUREMENT_PROFILE);
        descriptor["offset"] = json!(offset);
        descriptor["total"] = json!(raw.len());
        descriptor["content_base64"] = json!(STANDARD.encode(&raw[offset..end]));
        descriptor["next_offset"] = json!((end < raw.len()).then_some(end));
        Ok(descriptor)
    }

    /// @brief 최초 게시 명령의 관련 기록을 읽어 첨부의 고정 등록 정보를 찾는다.
    pub(super) fn measurement_attachments(&self, published: &crate::archive::MeasurementPublications,
        selected: Option<Uuid>) -> Result<BTreeMap<Uuid, Value>>
    {
        let mut attachments = self.state.measurement_attachments.iter()
            .filter(|(id, _)| selected.is_none_or(|selected| selected == **id))
            .map(|(&id, descriptor)| (id, descriptor.clone())).collect::<BTreeMap<_, _>>();
        for (&id, descriptor) in &attachments
        {
            self.verified_attachment_descriptor(descriptor, id)?;
        }
        for (&record_id, (revision, reference, collection)) in published
        {
            if *collection != "records"
            {
                continue;
            }
            let document = self.measurement_revision(*revision)?;
            let entry = registry_entry(&document, "records", record_id)?.filter(|entry| entry["artifact"] == *reference)
                .ok_or(Error::Integrity("측정 기록의 생성 개정에 같은 원문 참조가 없습니다."))?;
            let stored = match self.measurement_artifact_json(reference, RECORD_LIMIT)
            {
                Ok(stored) => stored,
                Err(Error::MissingArtifact(_)) => continue,
                Err(error) => return Err(error),
            };
            let record = validate_wrapper(&stored, entry)?;
            for item in required_list(&record["attachments"], 16)?
            {
                let id = uuid_value(&item["id"])?;
                if selected.is_some_and(|selected| selected != id)
                {
                    continue;
                }
                self.verified_attachment_descriptor(item, id)?;
                if attachments.get(&id).is_some_and(|previous| previous != item)
                {
                    return Err(Error::Integrity("같은 첨부 식별자의 원래 정보가 다릅니다."));
                }
                attachments.insert(id, item.clone());
            }
        }
        Ok(attachments)
    }

    /// @brief 기록의 원래 양식과 복소 표본을 독립적으로 확인한 뒤 같은 고정 참조로 돌려준다.
    pub fn read_measurement_record(&self, revision: Uuid, id: Uuid, digest: &str, now: i64) -> Result<Value>
    {
        self.measurement_record_view(revision,id,digest,now,false)
    }

    /// @brief 작업 화면에서 최신 값에 대응하는 조상 기록의 원래 수량 입력까지 확인한다.
    pub fn read_measurement_workbench_record(&self, revision: Uuid, id: Uuid, digest: &str, now: i64) -> Result<Value>
    {
        self.measurement_record_view(revision,id,digest,now,true)
    }

    fn measurement_record_view(&self, revision: Uuid, id: Uuid, digest: &str, now: i64, with_quantity_inputs: bool) -> Result<Value>
    {
        let (original, entry) = self.measurement_entry(revision, id, digest, "records")?;
        let loaded = self.open_measurement_record(original, &entry)?;
        let record = loaded.record();
        let source = &loaded.source;
        let table = NetworkPage::decode(&source.dataset)?;
        let mut result = json!({"profile":MEASUREMENT_PROFILE,"project_id":self.id(),"revision_id":self.head(),
            "source_revision":source.revision,"record_ref":{"id":id,"sha256":digest,"revision_id":original},
            "record":record,"source":source.source,"pin":source.pin,"descriptor":table.descriptor(&source.dataset),
            "page":table.page([0,0],0,201)?,"summary":loaded.summary()?,"context_assessment":loaded.context_assessment,"form":form(record,now)?,
            "original_input":loaded.stored["input"],"execution":loaded.stored["execution"],
            "evidence_scope":{"physical_setup_snapshot":"제출 원문/첨부 근거 보존; 환경 개정의 자동 연결은 수행하지 않음",
                "external_processing":"입출력 자료의 소유/hash 확인; 보정 실행/재현 또는 물리 정확도 합격 아님"}});
        if canonical_bytes(&result)?.len() > RESPONSE_LIMIT
        {
            return Err(Error::Resource("측정 응답이 256 KiB를 초과했습니다. 작은 페이지로 조회하십시오."));
        }
        if with_quantity_inputs
        {
            match self.measurement_quantity_inputs(original,&loaded.stored,source)
            {
                Ok(inputs) => result["quantity_inputs"] = Value::Object(inputs),
                Err(error) => result["quantity_inputs_error"] = json!(error.to_string()),
            }
        }
        Ok(result)
    }

    pub(super) fn open_measurement_record(&self, original: Uuid, entry: &Value) -> Result<OpenedMeasurementRecord>
    {
        let stored = self.measurement_artifact_json(&entry["artifact"], RECORD_LIMIT)?;
        let record = validate_wrapper(&stored, entry)?;
        let source = self.measurement_source(&record["data_anchor"], original)?;
        self.verify_measurement_evidence(record, original, None)?;
        let (_, context_assessment) = assessments(record, &source.dataset)?;
        Ok(OpenedMeasurementRecord {stored,source,context_assessment})
    }

    pub(super) fn verify_measurement_evidence(&self, record: &Value, original: Uuid, registered: Option<&BTreeMap<Uuid, Value>>) -> Result<()>
    {
        let mut seen = BTreeSet::new();
        for item in required_list(&record["attachments"], 16)?
        {
            let id = uuid_value(&item["id"])?;
            if registered.is_some_and(|items| items.get(&id) != Some(item))
            {
                return Err(Error::Integrity("측정 첨부 원문이 현재 프로젝트의 보관 기록과 다릅니다."));
            }
            self.verified_attachment_descriptor(item, id)?;
            if !seen.insert(id)
            {
                return Err(Error::Conflict("측정 첨부 원문 ID가 중복됩니다."));
            }
        }
        for key in EVIDENCE_SECTIONS
        {
            self.verify_evidence_tree(&record[*key], registered, 0)?;
        }
        let snapshot = &record["specimen"]["design_snapshot"]["value"];
        if has_fields(snapshot, &["snapshot_id","content_hash"])
        {
            let id = uuid_value(&snapshot["snapshot_id"])?;
            let stored = self.registered_snapshot(id)?.ok_or(Error::Integrity("선택한 설계 snapshot의 고정 hash가 다릅니다."))?;
            if stored["content_hash"] != snapshot["content_hash"]
            {
                return Err(Error::Integrity("선택한 설계 snapshot의 고정 hash가 다릅니다."));
            }
            self.frozen_source(&stored)?;
        }
        for (position, row) in required_list(&record["external_processing"], 32)?.iter().enumerate()
        {
            if row["order"].as_u64() != Some(position as u64)
            {
                return Err(Error::Integrity("외부 처리 기록의 명시한 순서가 다릅니다."));
            }
            for key in ["input_anchor", "output_anchor"]
            {
                if !row[key].is_null()
                {
                    self.measurement_source(&row[key], original)?;
                }
            }
        }
        Ok(())
    }

    /// @brief 등록 키, 설명의 식별자와 원문 경로가 같은 첨부를 가리키는지 확인한다.
    fn verified_attachment_descriptor(&self, descriptor: &Value, id: Uuid) -> Result<()>
    {
        let artifact = &descriptor["artifact"];
        self.validate_attachment_reference(artifact, Some(id))?;
        if !has_fields(descriptor, &["id","name","role","media_type","artifact"]) || descriptor["id"] != json!(id)
            || !valid_text(&descriptor["name"], 256) || !descriptor["media_type"].as_str().is_some_and(super::measurement_attachment::valid_media_type)
            || !matches!(descriptor["role"].as_str(), Some("calibration" | "specimen" | "environment" | "processing" | "other"))
        {
            return Err(Error::Integrity("측정 첨부의 원래 식별자와 설명을 확인할 수 없습니다."));
        }
        let identity = canonical_hash(&json!({"name":descriptor["name"],"role":descriptor["role"],
            "media_type":descriptor["media_type"],"sha256":artifact["sha256"]}))?;
        if Uuid::new_v5(&self.id(), format!("measurement-attachment:{identity}").as_bytes()) != id
        {
            return Err(Error::Integrity("측정 첨부의 원래 식별자와 설명이 일치하지 않습니다."));
        }
        Ok(())
    }

    fn verify_evidence_tree(&self, value: &Value, registered: Option<&BTreeMap<Uuid, Value>>, depth: usize) -> Result<()>
    {
        if depth > 16
        {
            return Err(Error::Resource("측정 근거의 중첩 상한을 초과했습니다."));
        }
        match value
        {
            Value::Object(fields) if ["uri","bytes","sha256"].iter().all(|key| fields.contains_key(*key)) =>
            {
                if registered.is_some_and(|items| !items.values().any(|item| item["artifact"] == *value))
                {
                    return Err(Error::Integrity("먼저 보관한 측정 첨부 원문만 근거로 연결할 수 있습니다."));
                }
                self.validate_attachment_reference(value, None)?;
                self.measurement_artifact(value, ATTACHMENT_LIMIT)?;
            }
            Value::Object(fields) =>
            {
                for child in fields.values()
                {
                    self.verify_evidence_tree(child, registered, depth + 1)?;
                }
            }
            Value::Array(items) =>
            {
                for child in items
                {
                    self.verify_evidence_tree(child, registered, depth + 1)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// @brief 첨부 목록과 총량 계산에 쓰기 전에 소유 프로젝트와 개별 원문의 바이트 상한을 검사한다.
    fn validate_attachment_reference(&self, artifact: &Value, expected: Option<Uuid>) -> Result<()>
    {
        let directory = format!("{}/measurement-attachments/", self.api_path()?);
        let id = artifact["uri"].as_str().and_then(|uri| uri.strip_prefix(&directory))
            .and_then(|uri| uri.strip_suffix("/source.bin"))
            .and_then(|name| Uuid::parse_str(name).ok().filter(|id| *name == id.to_string()))
            .ok_or(Error::Integrity("먼저 보관한 측정 첨부 원문만 근거로 연결할 수 있습니다."))?;
        if !has_fields(artifact, &["uri","sha256","bytes"]) || expected.is_some_and(|expected| expected != id)
            || !artifact["sha256"].as_str().is_some_and(crate::archive::valid_digest)
        {
            return Err(Error::Integrity("측정 첨부 원문의 소유권 또는 고정 참조가 다릅니다."));
        }
        if artifact["bytes"].as_u64().is_none_or(|bytes| !(1..=ATTACHMENT_LIMIT).contains(&bytes))
        {
            return Err(Error::Resource("산출물 참조의 크기가 상한을 벗어났습니다."));
        }
        Ok(())
    }
}

fn validate_wrapper<'a>(stored: &'a Value, entry: &Value) -> Result<&'a Value>
{
    if !has_fields(stored, &["schema","record","input","execution"]) || stored["schema"] != "rfad.measurement-document/0.1"
    {
        return Err(Error::Version("지원하지 않는 측정 기록 파일입니다."));
    }
    let record = &stored["record"];
    if !has_fields(record, FIELDS) || record["schema"] != "rfad.measurement-record/0.1"
        || !stored["input"].is_object() || !record["extra"].is_object()
        || !matches!(record["data_class"].as_str(), Some("measurement" | "synthetic_fixture" | "unknown"))
        || !valid_text(&record["reason"], 4096) || !valid_text(&record["name"], 256)
    {
        return Err(Error::Integrity("보존한 측정 기록의 스키마나 필드가 다릅니다."));
    }
    if ["id","name","previous_record_id"].iter().any(|key| record[*key] != entry[*key])
    {
        return Err(Error::Integrity("측정 색인과 실제 기록이 다릅니다."));
    }
    if let Value::Object(execution) = &stored["execution"]
    {
        if execution.len() != 5 || execution.get("schema").and_then(Value::as_str) != Some("rfad.host-execution/0.1")
            || !valid_text(&stored["execution"]["operation"], 4096)
            || ["input_sha256","identity_hash","result_hash"].iter().any(|key| !execution.get(*key)
                .and_then(Value::as_str).is_some_and(crate::archive::valid_digest))
        {
            return Err(Error::Integrity("보존한 실행 영수증 형식이 다릅니다."));
        }
    }
    else if !stored["execution"].is_null()
    {
        return Err(Error::Integrity("보존한 실행 영수증 형식이 다릅니다."));
    }
    Ok(record)
}

pub(super) fn assessments(record: &Value, dataset: &Value) -> Result<(Vec<Value>, Value)>
{
    let mut diagnostics = Vec::new();
    for (section, fields) in SECTIONS
    {
        if record[*section].is_null()
        {
            continue;
        }
        let group = record[*section].as_object().ok_or(Error::Integrity("측정 조건의 원래 묶음을 확인할 수 없습니다."))?;
        if group.len() != fields.len() + 1 || !group.get("source_refs").is_some_and(Value::is_array)
        {
            return Err(Error::Integrity("측정 조건의 원래 필드가 다릅니다."));
        }
        for (key, _, kind) in *fields
        {
            let leaf = group.get(*key).ok_or(Error::Integrity("측정 조건의 원래 필드가 없습니다."))?;
            if leaf.is_null()
            {
                continue;
            }
            let field = format!("{section}.{key}");
            let evidence = leaf["evidence"].as_str().filter(|value| EVIDENCE.contains(value));
            if !has_fields(leaf, &["value","evidence","source_refs"]) || evidence.is_none()
                || !leaf["source_refs"].is_array() || (evidence == Some("unknown") && !leaf["value"].is_null())
            {
                return Err(Error::Integrity("측정 조건의 보존 값과 근거가 다릅니다."));
            }
            if !leaf["value"].is_null()
            {
                leaf_diagnostics(&leaf["value"], kind, evidence, &field, &mut diagnostics)?;
            }
        }
    }
    uncertainty_diagnostics(record, dataset, &mut diagnostics)?;
    let issues = diagnostics.clone();
    for (section, key) in [("specimen","identifier"),("acquisition","instrument"),("acquisition","measured_at"),
        ("calibration","method"),("calibration","port_ids"),("calibration","frequency_range_hz"),
        ("calibration","reference_planes"),("fixture","mounting_notes")]
    {
        let value = &record[section][key]["value"];
        if value.is_null() || value.as_array().is_some_and(Vec::is_empty)
        {
            issue(&mut diagnostics, &format!("{section}.{key}"),"missing_context","시료/취득/교정/장착 근거가 미정입니다.");
        }
    }
    calibration_diagnostics(record, dataset, &mut diagnostics)?;
    if record["uncertainty"].as_array().is_some_and(Vec::is_empty)
    {
        issue(&mut diagnostics,"uncertainty","missing_uncertainty","불확도 근거가 미정입니다.");
    }
    let status = if diagnostics.iter().any(|item| matches!(item["code"].as_str(), Some("outside_calibration" | "uncovered_ports" | "plane_mismatch")))
    {
        "incompatible_scope"
    }
    else if diagnostics.is_empty()
    {
        "recorded"
    }
    else
    {
        "incomplete"
    };
    Ok((issues, json!({"status":status,"diagnostics":diagnostics,"condition_differences":[],"measurement_validated":false,
        "physical_acceptance":"not_established","uncertainty_propagation":"not_performed","external_processing_reproduced":false})))
}

fn leaf_diagnostics(value: &Value, kind: &str, evidence: Option<&str>, field: &str, diagnostics: &mut Vec<Value>) -> Result<()>
{
    if evidence == Some("planned")
    {
        issue(diagnostics,field,"planned_only","계획값이며 수행된 측정/교정의 근거가 아닙니다.");
    }
    match kind
    {
        "datetime" =>
        {
            let text = value.as_str().ok_or(Error::Integrity("보존한 측정 시각의 형식이 다릅니다."))?;
            if !text.ends_with('Z') && !text.get(10..).is_some_and(|text| text.contains(['+', '-']))
            {
                issue(diagnostics,field,"timezone_missing","원문 시각의 UTC offset이 미정입니다.");
            }
        }
        "text" if !valid_text(value, 4096) => return Err(Error::Integrity("보존한 측정 문자열의 형식이 다릅니다.")),
        _ => ()
    }
    Ok(())
}

fn uncertainty_diagnostics(record: &Value, dataset: &Value, diagnostics: &mut Vec<Value>) -> Result<()>
{
    let frequencies = required_list(&dataset["frequency_hz"], 1001)?;
    for row in required_list(&record["uncertainty"], 32)?
    {
        let id = uuid_value(&row["id"])?;
        let field = format!("uncertainty.{id}");
        let scope = &row["scope"];
        let indices = &scope["sample_indices"];
        let band = frequency_band(&scope["frequency_range_hz"])?;
        if !indices.is_null()
        {
            let mut previous = None;
            for sample in required_list(indices, 1001)?
            {
                let index = sample.as_u64().and_then(|value| usize::try_from(value).ok())
                    .filter(|index| previous.is_none_or(|previous| *index > previous))
                    .ok_or(Error::Integrity("불확도 표본 순번은 중복 없는 증가 정수입니다."))?;
                let frequency = frequencies.get(index).and_then(Value::as_f64)
                    .ok_or(Error::Conflict("불확도에 없는 표본 순번을 참조했습니다."))?;
                if band.as_ref().is_some_and(|bounds| !bounds.contains(&frequency))
                {
                    return Err(Error::Conflict("명시 표본 순번과 불확도 주파수 범위가 서로 다릅니다."));
                }
                previous = Some(index);
            }
        }
        let kind = &row["form"];
        let correlation = &row["correlation"];
        if row["value"].is_null() || kind == "unspecified" || row["scale"] == "unspecified"
            || (scope["frequency_range_hz"].is_null() && indices.is_null()) || indices.as_array().is_some_and(Vec::is_empty)
            || (kind == "expanded" && row["coverage_factor"].is_null()) || correlation["state"] == "unknown"
            || (correlation["state"] == "documented" && correlation["reference"].is_null())
        {
            issue(diagnostics,&field,"incomplete_uncertainty","불확도 크기/범위/정의 또는 근거가 미정입니다.");
        }
        if matches!(kind.as_str(), Some("standard" | "combined_standard")) && !row["coverage_factor"].is_null()
        {
            issue(diagnostics,&field,"coverage_not_applied","표준 불확도의 제출 k를 임의 적용하지 않습니다.");
        }
        if let Some(band) = band
        {
            if !frequencies.iter().any(|v| v.as_f64().is_some_and(|hz| band.contains(&hz)))
            {
                issue(diagnostics,&field,"outside_dataset","불확도 범위 안에 실제 자료 표본이 없습니다.");
            }
        }
    }
    Ok(())
}

fn calibration_diagnostics(record: &Value, dataset: &Value, diagnostics: &mut Vec<Value>) -> Result<()>
{
    let ports = required_list(&dataset["port_ids"], 12)?;
    let declared = &record["calibration"]["port_ids"]["value"];
    let planes = &record["calibration"]["reference_planes"]["value"];
    if !declared.is_null()
    {
        let declared = required_list(declared, 2)?;
        verify_ports(declared.iter(), ports)?;
        if ports.iter().any(|port| !declared.contains(port))
        {
            issue(diagnostics,"calibration.port_ids","uncovered_ports","일부 자료 포트의 교정 근거가 없습니다.");
        }
    }
    if let Some(band) = frequency_band(&record["calibration"]["frequency_range_hz"]["value"])?
    {
        if required_list(&dataset["frequency_hz"], 1001)?.iter().any(|v| v.as_f64().is_none_or(|hz| !band.contains(&hz)))
        {
            issue(diagnostics,"calibration.frequency_range_hz","outside_calibration","교정 범위 밖의 자료 표본이 있습니다.");
        }
    }
    if !planes.is_null()
    {
        let planes = required_list(planes, 2)?;
        verify_ports(planes.iter().map(|item| &item["port_id"]), ports)?;
        let field = "calibration.reference_planes";
        for item in planes
        {
            let port = ports.iter().position(|port| *port == item["port_id"])
                .ok_or(Error::Conflict("측정 기록에 원본 자료에 없는 포트가 있습니다."))?;
            let actual = &dataset["reference_planes"][port];
            if actual.is_null() || item["reference_plane"].is_null()
            {
                issue(diagnostics,field,"plane_unknown","자료 또는 교정 기준면이 미정입니다.");
            }
            else if *actual != item["reference_plane"]
            {
                issue(diagnostics,field,"plane_mismatch","자료와 교정 기준면이 다릅니다.");
            }
            if declared.as_array().is_some_and(|values| !values.contains(&item["port_id"]))
            {
                issue(diagnostics,field,"uncovered_ports","기준면의 포트가 명시 교정 포트 목록에 없습니다.");
            }
        }
        if ports.iter().any(|port| !planes.iter().any(|item| item["port_id"] == *port))
        {
            issue(diagnostics,field,"uncovered_planes","일부 포트의 교정 기준면이 미정입니다.");
        }
    }
    Ok(())
}

fn verify_ports<'a>(submitted: impl Iterator<Item = &'a Value>, original: &[Value]) -> Result<()>
{
    let mut seen = BTreeSet::new();
    for id in submitted
    {
        if !seen.insert(uuid_value(id)?) || !original.contains(id)
        {
            return Err(Error::Conflict("측정 기록에 중복되었거나 원본 자료에 없는 포트가 있습니다."));
        }
    }
    Ok(())
}

pub(super) fn record_summary(record: &Value, dataset: &Value, assessment: &Value) -> Result<Value>
{
    if record.is_null()
    {
        return Ok(json!({"name":"측정 기록 없음","data_class":"unknown","specimen":"미정","calibration":"미정",
            "reference_planes":"미정","uncertainty":"미정","measurement_validated":false}));
    }
    let uncertainty = required_list(&record["uncertainty"], 32)?.len();
    Ok(json!({"name":record["name"],"data_class":record["data_class"],
        "specimen":measurement_leaf_display("specimen.identifier",&record["specimen"]["identifier"],dataset)?,
        "calibration":measurement_leaf_display("calibration.method",&record["calibration"]["method"],dataset)?,
        "reference_planes":measurement_leaf_display("calibration.reference_planes",&record["calibration"]["reference_planes"],dataset)?,
        "uncertainty":if uncertainty == 0 {"미정".to_owned()} else {format!("{uncertainty}개 제출 기록")},
        "measurement_validated":false,"context_status":assessment["status"]}))
}

/// @brief 보존한 조건을 단위와 제출 근거 라벨로 표시하며 원문 객체는 유지한다.
pub(super) fn measurement_leaf_display(path: &str, leaf: &Value, dataset: &Value) -> Result<String>
{
    let value = &leaf["value"];
    if value.is_null()
    {
        return Ok("미정".to_owned());
    }
    let text = if matches!(path, "calibration.port_ids" | "calibration.reference_planes")
    {
        let ids = required_list(&dataset["port_ids"], 12)?;
        let names = required_list(&dataset["port_names"], 12)?;
        let parts = required_list(value, 12)?.iter().map(|item| {
            let id = if item.is_string() {item} else {&item["port_id"]};
            let index = ids.iter().position(|entry| entry == id)
                .ok_or(Error::Conflict("측정 기록에 원본 자료에 없는 포트가 있습니다."))?;
            let name = names[index].as_str().filter(|name| !name.is_empty())
                .map_or_else(|| format!("자료 포트 {} (이름 미정)", index + 1), str::to_owned);
            if item.is_string()
            {
                return Ok(name);
            }
            Ok(format!("{name}: {}", item["reference_plane"].as_str().filter(|plane| !plane.is_empty()).unwrap_or("미정")))
        }).collect::<Result<Vec<_>>>()?;
        if parts.is_empty() {"기록 없음".to_owned()} else {parts.join("; ")}
    }
    else if matches!(path, "acquisition.if_bandwidth_hz" | "calibration.frequency_range_hz")
    {
        let numbers = value.as_array().map_or_else(|| std::slice::from_ref(value), Vec::as_slice).iter()
            .map(|value| value.as_f64().ok_or(Error::Integrity("측정 조건의 보존 주파수가 유효하지 않습니다.")))
            .collect::<Result<Vec<_>>>()?;
        let largest = numbers.iter().map(|number| number.abs()).fold(0.0, f64::max);
        let (unit, scale) = if largest >= 1e9 {("GHz",1e9)} else if largest >= 1e6 {("MHz",1e6)}
            else if largest >= 1e3 {("kHz",1e3)} else {("Hz",1.0)};
        let shown = numbers.into_iter().map(|number| display_number(number / scale)).collect::<Vec<_>>().join(" ~ ");
        format!("{shown} {unit}")
    }
    else if let (Some(number), Some(unit)) = (value["number"].as_f64(), value["unit"].as_str())
    {
        if has_fields(value, &["number","unit"])
        {
            format!("{} {unit}", display_number(number))
        }
        else
        {
            display(value, 0)
        }
    }
    else
    {
        display(value, 0)
    };
    Ok(evidence_label(&text, leaf))
}

fn evidence_label(text: &str, leaf: &Value) -> String
{
    let evidence = match leaf["evidence"].as_str()
    {
        Some("planned") => "계획",
        Some("declared") => "명시",
        Some("reported") => "제출 근거",
        _ => "미정",
    };
    format!("{text} ({evidence})")
}

fn issue(diagnostics: &mut Vec<Value>, field: &str, code: &str, message: &str)
{
    diagnostics.push(json!({"field_path":field,"code":code,"message":message}));
}

fn has_fields(value: &Value, expected: &[&str]) -> bool
{
    value.as_object().is_some_and(|fields| fields.len() == expected.len() && expected.iter().all(|key| fields.contains_key(*key)))
}

fn valid_text(value: &Value, max: usize) -> bool
{
    value.as_str().is_some_and(|text| !text.trim().is_empty() && text.chars().count() <= max && !text.chars().any(|ch| ch < ' '))
}

fn required_list(value: &Value, maximum: usize) -> Result<&[Value]>
{
    value.as_array().filter(|items| items.len() <= maximum).map(Vec::as_slice)
        .ok_or(Error::Integrity("보존한 측정 기록의 목록 형식이나 규모가 다릅니다."))
}

fn uuid_value(value: &Value) -> Result<Uuid>
{
    value.as_str().and_then(|text| Uuid::parse_str(text).ok().filter(|id| id.to_string() == text))
        .ok_or(Error::Integrity("보존한 측정 기록에 정규 UUID가 필요합니다."))
}

fn frequency_band(value: &Value) -> Result<Option<std::ops::RangeInclusive<f64>>>
{
    if value.is_null()
    {
        return Ok(None);
    }
    let band = required_list(value, 2)?;
    if let [lo, hi] = band
    {
        if let (Some(lo), Some(hi)) = (lo.as_f64(), hi.as_f64())
        {
            if lo >= 0.0 && lo <= hi
            {
                return Ok(Some(lo..=hi));
            }
        }
    }
    Err(Error::Integrity("보존한 측정 대역의 형식이 다릅니다."))
}
