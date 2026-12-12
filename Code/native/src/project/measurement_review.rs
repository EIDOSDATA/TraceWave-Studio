//! @brief 고정 결과에 대한 측정 기록을 검토하고 한 개정으로 게시한다.

mod values;
mod report;
mod alignment;
mod publication;

use super::measurement_history::{MEASUREMENT_PROFILE, REGISTRY, RESPONSE_LIMIT, registry_rows};
use super::measurement_record::{RECORD_LIMIT, assessments, record_summary};
use super::network_import::{NETWORK_LIBRARY, NetworkImportFiles};
use super::network_page::NetworkPage;
use super::*;
use crate::archive::MeasurementPublications;
use crate::protocol::{measurement_reference, result_pin_input, result_source_input};

const COLLECTIONS: &[&str] = &["records","alignments","comparisons"];
const NETWORK_COLLECTIONS: &[&str] = &["datasets","circuits","assessments"];
const REVIEW_FIELDS: &[&str] = &["expected_revision","draft_time_utc","operation","parameters"];

struct Candidate
{
    document: Value,
    preview: Value,
    files: BTreeMap<String, Vec<u8>>,
}

struct MeasurementOutput
{
    entry: Value,
    output: Value,
    network: Option<Value>,
    files: BTreeMap<String, Vec<u8>>,
}

struct RecordSource
{
    anchor: Value,
    dataset_id: Value,
    dataset: Value,
    table: NetworkPage,
    previous: Option<Value>,
}

impl Project
{
    /// @brief GPUI와 공개 요청에 같은 닫힌 검토 입력과 고정 후보를 사용한다.
    pub fn preview_measurement_edit(&self, input: &Value) -> Result<Value>
    {
        crate::protocol::measurement_review_input(input)?;
        self.preview_measurement_record(input)
    }

    /// @brief 검토한 화면 후보를 공용 개정 기록자로 게시하고 최초 기록 참조를 반환한다.
    pub fn apply_measurement_review(&mut self, input: &Value, review_hash: &str, command: Uuid) -> Result<Value>
    {
        self.apply_measurement_review_after(input,review_hash,command,|| Ok(()))
    }

    pub(super) fn apply_measurement_review_after(&mut self, input: &Value, review_hash: &str, command: Uuid,
        check: impl FnOnce() -> Result<()>) -> Result<Value>
    {
        crate::protocol::measurement_review_input(input)?;
        if !crate::archive::valid_digest(review_hash)
        {
            return Err(Error::Integrity("측정 후보의 정규 검토 SHA-256이 필요합니다."));
        }
        let request_key = Uuid::new_v5(&command, b"tracewave-measurement-review");
        let request_hash = canonical_hash(&json!({"method":"measurement.apply","input":input,"review_hash":review_hash}))?;
        self.reject_other_response_key(request_key, &request_hash, OffsetDateTime::now_utc().unix_timestamp())?;
        if self.state.jobs.contains_key(&request_key)
        {
            return Err(Error::Conflict("편집에 이미 다른 작업의 요청 키를 사용했습니다."));
        }
        if !self.state.receipts.contains_key(&request_key)
        {
            check()?;
        }
        let mut apply = input.clone();
        apply["review_hash"] = json!(review_hash);
        let receipt = self.commit_measurement_record(PendingEdit {request_key,request_hash,command_id:command,
            revision_id:Uuid::new_v4(),changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,
            public_expires_at:None}, &apply)?;
        let metadata = self.state.receipts.get(&request_key).and_then(|entry| entry.native_command.as_ref());
        if let Some(NativeCommand::Measurement {metadata, ..}) = metadata
        {
            return Ok(json!({"id":metadata["record_id"],"sha256":metadata["record_artifact"]["sha256"],"revision_id":receipt.new_revision}));
        }
        Err(Error::Integrity("측정 적용이 반환할 최초 생성 개정이 없습니다."))
    }

    /// @brief 저장 상태를 바꾸지 않고 고정 원본과 측정 변경의 적용 가능성을 반환한다.
    pub(crate) fn preview_measurement_record(&self, input: &Value) -> Result<Value>
    {
        match self.prepare_measurement_record(input)
        {
            Ok(candidate) => Ok(candidate.preview),
            Err(error) =>
            {
                let text = error.to_string();
                let (code, message) = text.split_once(' ').unwrap_or(("E_SCHEMA", "측정 후보를 준비할 수 없습니다."));
                Ok(json!({"profile":MEASUREMENT_PROFILE,"project_id":self.id(),"revision_id":self.head(),
                    "operation":input["operation"],"can_apply":false,"review_hash":null,"record_id":null,
                    "record_ref":null,"record":null,"descriptor":null,"page":null,"summary":null,
                    "issues":[{"code":if code == "E_IO" {"E_DISK"} else {code},"message":message,"details":{}}]}))
            }
        }
    }

    /// @brief 사용자가 검토한 후보와 동일한 원문을 봉인하고 기존 이력 기록자로 적용한다.
    pub(super) fn commit_measurement_record(&mut self, mut edit: PendingEdit, input: &Value) -> Result<MoveReceipt>
    {
        let expected = uuid(&input["expected_revision"])?;
        if let Some(receipt) = self.replay_or_check(edit.request_key, edit.command_id, expected, &edit.request_hash)?
        {
            return Ok(receipt);
        }
        let candidate = self.prepare_measurement_record(input)?;
        let preview = &candidate.preview;
        if preview["review_hash"] != input["review_hash"]
        {
            return Err(Error::Conflict("원본/측정 입력/계산 환경 또는 검토 결과가 바뀌었습니다. 다시 검토하십시오."));
        }
        let mut ids = BTreeSet::new();
        for collection in COLLECTIONS
        {
            for entry in registry_rows(&candidate.document, collection)?
            {
                ids.insert(uuid(&entry["id"])?);
            }
        }
        edit.changed_ids = ids.iter().copied().collect();
        let mut scopes = vec!["revision","measurement","exports"];
        if matches!(preview["operation"].as_str(), Some("import_record" | "align"))
        {
            let library = &candidate.document["extensions"][NETWORK_LIBRARY];
            let mut network_ids = BTreeSet::new();
            for entry in NETWORK_COLLECTIONS.iter().flat_map(|key| library[*key].as_array().into_iter().flatten())
            {
                let id = uuid(&entry["id"])?;
                if !ids.contains(&id)
                {
                    network_ids.insert(id);
                }
            }
            edit.changed_ids.extend(network_ids);
            scopes.extend(["network","metrics","assessment"]);
        }
        let scopes = scopes.into_iter().map(str::to_owned).collect::<Vec<_>>();
        edit.invalidation_set = Some(scopes.clone());
        let metadata = json!({"operation":preview["operation"],"review_hash":preview["review_hash"],
            "record_id":preview["record_id"],"record_artifact":preview["record_artifact"],
            "draft_time_utc":input["draft_time_utc"],"engine":preview["engine"]});
        edit.native_command = Some(NativeCommand::Measurement {metadata,dataset_id:preview["dataset_id"].clone()});
        let mut history = self.edit_history().clone();
        history.record(Edit {before:expected,after:edit.revision_id,command_id:Some(edit.command_id),target:EditTarget::Archive {
            changed_ids:edit.changed_ids.clone(),undo_changed_ids:None,undo_invalidation:scopes.clone(),redo_invalidation:scopes,
        }});
        if preview["operation"] == "import_record"
        {
            return self.commit_edit_with_publication(candidate.document, edit, history, |project, id, raw, state|
            {
                project.publish_measurement_import(&candidate.files, id, raw, state)
            });
        }
        for (uri, raw) in &candidate.files
        {
            self.seal_project_source(uri, raw)?;
        }
        self.commit_edit(candidate.document, edit, history)
    }

    /// @brief 접수한 원래 개정과 응답을 읽으며 현재 head를 다시 사용하지 않는다.
    pub(crate) fn committed_measurement_record(&self, epoch: Uuid, key: &str) -> Result<Value>
    {
        let key = external_key(epoch, key)?;
        measurement_response(self.state.receipts.get(&key).ok_or(Error::Integrity("측정 적용 영수증이 없습니다."))?)
    }

    /// @brief 원래 ZIP과 네이티브 편집 명령에서 최초 게시 개정을 확인한다.
    pub(super) fn measurement_publications(&self) -> Result<MeasurementPublications>
    {
        let mut records = crate::archive::original_measurement_publications(&self.root, self.id())?;
        for receipt in self.state.receipts.values()
        {
            let Some(NativeCommand::Measurement {metadata, ..}) = &receipt.native_command else
            {
                continue;
            };
            let collection = measurement_collection(&metadata["operation"])
                .ok_or(Error::Integrity("측정 적용 기록의 작업 종류가 다릅니다."))?;
            let id = uuid(&metadata["record_id"])?;
            let original = (receipt.receipt.new_revision, metadata["record_artifact"].clone(), collection);
            if records.get(&id).is_some_and(|previous| previous != &original)
            {
                return Err(Error::Integrity("측정 기록의 생성 개정 또는 게시 참조가 모호합니다."));
            }
            records.insert(id, original);
        }
        Ok(records)
    }

    fn prepare_measurement_record(&self, input: &Value) -> Result<Candidate>
    {
        let expected = uuid(&input["expected_revision"])?;
        if expected != self.head()
        {
            return Err(Error::Conflict("측정 기록의 기준 개정이 바뀌었습니다. 원본을 다시 조회하십시오."));
        }
        let mut document = self.read_revision(expected)?;
        let base = canonical_hash(&document)?;
        let parameters = &input["parameters"];
        let operation = &input["operation"];
        values::validate_name(&parameters["name"])?;
        if operation != "align"
        {
            values::text(&parameters["reason"], 512)?;
        }
        let seed = canonical_hash(&json!({"base":base,"operation":operation,"parameters":parameters,"draft_time_utc":input["draft_time_utc"]}))?;
        let id = Uuid::new_v5(&self.id(), format!("measurement:{seed}").as_bytes());

        let collection = measurement_collection(operation).ok_or(Error::Unsupported("지원하지 않는 측정 후보 작업입니다."))?;
        let rows = registry_rows(&document, collection)?;
        if rows.len() >= 32
        {
            return Err(Error::Resource("측정 기록은 종류별 32개까지 보존할 수 있습니다."));
        }
        let mut registry = document["extensions"][REGISTRY].clone();
        if registry.is_null()
        {
            registry = json!({"schema":"rfad.measurement-registry/0.1","records":[],"alignments":[],"comparisons":[]});
        }
        let published = self.measurement_publications()?;
        if published.contains_key(&id)
        {
            return Err(Error::Conflict("측정 기록 ID가 중복됩니다."));
        }
        let MeasurementOutput {entry,output,network,files} = match operation.as_str()
        {
            Some("compare_record") => self.prepare_comparison_report(input, id, expected)?,
            Some("align") => self.prepare_alignment(&document, input, id, expected)?,
            _ => self.prepare_specimen_record(&document, input, id, &base, rows, &published)?,
        };
        let records = registry[collection].as_array_mut().ok_or(Error::Integrity("측정 기록 목록의 형식이 다릅니다."))?;
        records.push(entry);
        records.sort_unstable_by(|left, right| left["id"].as_str().cmp(&right["id"].as_str()));
        if canonical_bytes(&registry)?.len() as u64 > RECORD_LIMIT
        {
            return Err(Error::Resource("측정 색인이 64 KiB를 초과했습니다."));
        }
        let network_replacement = network.as_ref().map(|library| replacement(&document["extensions"][NETWORK_LIBRARY], library)).transpose()?;
        let replacement = json!({"registry":replacement(&document["extensions"][REGISTRY], &registry)?,"network":network_replacement});
        document["extensions"][REGISTRY] = registry;
        if let Some(library) = network
        {
            document["extensions"][NETWORK_LIBRARY] = library;
        }
        let document_bytes = canonical_bytes(&document)?.len();
        if document_bytes > 512 * 1024
        {
            return Err(Error::Resource("측정 기록을 포함한 프로젝트가 512 KiB를 초과했습니다."));
        }
        for (uri, raw) in &files
        {
            self.verify_existing_measurement_source(uri, raw)?;
        }
        let digests = files.iter().map(|(name,raw)| (name,sha256(raw))).collect::<BTreeMap<_, _>>();
        let review_input = REVIEW_FIELDS.iter().map(|key| (*key,&input[*key])).collect::<BTreeMap<_, _>>();
        let review_hash = canonical_hash(&json!({"profile":MEASUREMENT_PROFILE,"base":base,"replacement":replacement,
            "input":review_input,"engine":output["engine"],"files":digests}))?;
        let mut preview = json!({"profile":MEASUREMENT_PROFILE,"project_id":self.id(),"revision_id":expected,"operation":operation,
            "can_apply":true,"record_id":id,"record_ref":{"id":id,"sha256":output["record_artifact"]["sha256"],"revision_id":null},
            "source_preserved":true,"artifact_count":files.len()+1,
            "artifact_bytes":files.values().map(Vec::len).sum::<usize>()+document_bytes,"review_hash":review_hash});
        preview.as_object_mut().expect("측정 검토는 객체입니다.").extend(output.as_object()
            .ok_or(Error::Integrity("측정 후보 응답이 객체가 아닙니다."))?.clone());
        if canonical_bytes(&preview)?.len() > RESPONSE_LIMIT
        {
            return Err(Error::Resource("측정 응답이 256 KiB를 초과했습니다. 작은 페이지로 조회하십시오."));
        }
        Ok(Candidate {document,preview,files})
    }

    fn prepare_specimen_record(&self, document: &Value, input: &Value, id: Uuid, base: &str, rows: &[Value],
        published: &MeasurementPublications) -> Result<MeasurementOutput>
    {
        let expected = uuid(&input["expected_revision"])?;
        let operation = &input["operation"];
        let parameters = &input["parameters"];
        let mut original_input = parameters.clone();
        let (source, engine, network, mut files) = if operation == "import_record"
        {
            let NetworkImportFiles {dataset,table,entry,library,engine,files} =
                self.prepare_measured_import(document, &parameters["network"], base)?;
            let anchor = json!({"kind":"network_artifact","project_id":self.id(),"dataset_id":entry["id"],
                "dataset":entry["dataset"],"raw":entry["raw"],"normalized_hdf5":entry["normalized_hdf5"]});
            let original = original_input["network"].as_object_mut()
                .ok_or(Error::Schema("측정 자료를 가져올 원본 입력이 필요합니다."))?;
            let transport = original.remove("source_base64").ok_or(Error::Schema("측정 자료의 전송 원문이 필요합니다."))?;
            let encoded = transport.as_str().ok_or(Error::Schema("측정 자료의 base64 원문이 필요합니다."))?;
            original.insert("source_transport_sha256".to_owned(),json!(sha256(encoded.as_bytes())));
            original.insert("source_artifact".to_owned(),entry["raw"].clone());
            let source = RecordSource {anchor,dataset_id:entry["id"].clone(),dataset,table,previous:None};
            (source,engine,Some(library),files)
        }
        else
        {
            let source = self.prepare_pinned_measurement_source(parameters, expected, rows)?;
            let (engine, manifest_uri, manifest_raw) = measurement_engine(&self.api_path()?)?;
            (source,engine,None,BTreeMap::from([(manifest_uri, manifest_raw)]))
        };
        let previous_record = source.previous.as_ref();
        let record = values::record(id, source.anchor, &input["draft_time_utc"], parameters, previous_record, &source.dataset)?;
        let registered = self.measurement_attachments(published, None)?;
        self.verify_measurement_evidence(&record, expected, Some(&registered))?;
        let (issues, assessment) = assessments(&record, &source.dataset)?;

        let stored = json!({"schema":"rfad.measurement-document/0.1","record":record,
            "input":{"operation":operation,"parameters":original_input,"draft_time_utc":input["draft_time_utc"],"host_engine":engine},
            "execution":null});
        let raw = canonical_bytes(&stored)?;
        if raw.len() as u64 > RECORD_LIMIT
        {
            return Err(Error::Resource("측정 기록과 원문 입력 합계가 64 KiB를 초과했습니다."));
        }
        let uri = format!("{}/measurement/{id}/record.json", self.api_path()?);
        let artifact = reference(&uri, &raw);
        files.insert(uri, raw);
        let table = source.table;
        let output = json!({
            "record":record,"record_artifact":artifact,"dataset_id":source.dataset_id,
            "descriptor":table.descriptor(&source.dataset),"page":table.page([0,0],0,201)?,
            "summary":record_summary(&record,&source.dataset,&assessment)?,"context_assessment":assessment,"issues":issues,"engine":engine,
            "changes":[{"field":"measurement","label":"시료와 교정 기록","before":previous_record.map(|old| &old["name"]),
                "after":record["name"],"original_dataset_preserved":true}]});
        let entry = json!({"id":id,"name":record["name"],"artifact":artifact,"previous_record_id":record["previous_record_id"]});
        Ok(MeasurementOutput {entry,output,network,files})
    }

    /// @brief 참조가 이미 있으면 원문과 대조하고 재사용 여부를 돌려준다.
    fn verify_existing_measurement_source(&self, uri: &str, raw: &[u8]) -> Result<bool>
    {
        crate::archive::validate_path(uri)?;
        let mut path = self.root.clone();
        for component in uri.split('/')
        {
            path.push(component);
            match fs::symlink_metadata(&path)
            {
                Ok(metadata) if !metadata.is_symlink() && path.canonicalize()? == path => (),
                Ok(_) => return Err(Error::Integrity("원문의 봉인 경로가 원래 프로젝트 폴더를 벗어났습니다.")),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
                Err(error) => return Err(error.into()),
            }
        }
        self.read_artifact_reference(&reference(uri, raw), raw.len() as u64)?;
        Ok(true)
    }

    fn prepare_pinned_measurement_source(&self, parameters: &Value, expected: Uuid, rows: &[Value]) -> Result<RecordSource>
    {
        result_source_input(&parameters["source"])?;
        result_pin_input(&parameters["pin"])?;
        let anchor = json!({"kind":"pinned_result","source":parameters["source"],"pin":parameters["pin"]});
        let source = self.measurement_source(&anchor, expected)?;
        let previous_ref = &parameters["previous_record"];
        let previous = if previous_ref.is_null()
        {
            None
        }
        else
        {
            let (revision, id, digest) = measurement_reference(previous_ref)?;
            let (original, entry) = self.measurement_entry(revision, id, digest, "records")?;
            let previous = self.open_measurement_record(original, &entry)?;
            if previous.source().source != source.source || previous.source().pin != source.pin
            {
                return Err(Error::Conflict("기록 수정은 이전 기록의 같은 원본에 적용하십시오. 다른 자료에는 새 기록을 만드십시오."));
            }
            if !rows.iter().any(|row| row == &entry)
            {
                return Err(Error::Conflict("현재 개정에 이전 측정 기록이 없습니다."));
            }
            if rows.iter().any(|row| row["previous_record_id"] == entry["id"])
            {
                return Err(Error::Conflict("하나의 과거 측정 기록에서 두 최신 기록으로 분기할 수 없습니다."));
            }
            Some(previous.record().clone())
        };
        let table = NetworkPage::decode(&source.dataset)?;
        Ok(RecordSource {anchor,dataset_id:source.source["dataset_id"].clone(),dataset:source.dataset,table,previous})
    }
}

/// @brief 현재 기록 검토·검증에 사용된 네이티브 소스의 불변 목록과 참조를 만든다.
fn measurement_engine(path: &str) -> Result<(Value, String, Vec<u8>)>
{
    let manifest = json!({"schema":"tracewave.native-measurement-source/0.1","version":env!("CARGO_PKG_VERSION"),
        "sources":{"measurement_review.rs":sha256(include_bytes!("measurement_review.rs")),
        "measurement_review/values.rs":sha256(include_bytes!("measurement_review/values.rs")),
        "measurement_record.rs":sha256(include_bytes!("measurement_record.rs")),
        "measurement_quantity.rs":sha256(include_bytes!("measurement_quantity.rs")),
        "measurement_form.rs":sha256(include_bytes!("measurement_form.rs")),
            "measurement_review/report.rs":sha256(include_bytes!("measurement_review/report.rs")),
            "measurement_review/alignment.rs":sha256(include_bytes!("measurement_review/alignment.rs")),
            "measurement_review/alignment/operations.rs":sha256(include_bytes!("measurement_review/alignment/operations.rs")),
            "measurement_review/alignment/renormalize.rs":sha256(include_bytes!("measurement_review/alignment/renormalize.rs")),
            "network_math.rs":sha256(include_bytes!("network_math.rs")),
            "network_math/matrix.rs":sha256(include_bytes!("network_math/matrix.rs")),
            "measurement_compare.rs":sha256(include_bytes!("measurement_compare.rs")),
            "result_conditions.rs":sha256(include_bytes!("result_conditions.rs")),
        "result_pages.rs":sha256(include_bytes!("result_pages.rs")),
            "network_page.rs":sha256(include_bytes!("network_page.rs")),
            "network_page/compare.rs":sha256(include_bytes!("network_page/compare.rs"))}});
    let raw = canonical_bytes(&manifest)?;
    let uri = format!("{path}/host-calculation-sources/{}.json", sha256(&raw));
    let engine = json!({"host_identity_hash":canonical_hash(&manifest)?,"host_source":reference(&uri,&raw)});
    Ok((engine,uri,raw))
}

fn measurement_collection(operation: &Value) -> Option<&'static str>
{
    match operation.as_str()
    {
        Some("record" | "import_record") => Some("records"),
        Some("align") => Some("alignments"),
        Some("compare_record") => Some("comparisons"),
        _ => None,
    }
}

pub(super) fn measurement_response(record: &ReceiptRecord) -> Result<Value>
{
    let (Some(NativeCommand::Measurement {metadata,dataset_id}), Some(public)) = (&record.native_command, &record.public) else
    {
        return Err(Error::Integrity("측정 적용 영수증의 형식이 다릅니다."));
    };
    let receipt = &record.receipt;
    Ok(json!({"project_id":receipt.project_id,"new_revision":receipt.new_revision,
        "revision_hash":receipt.revision_hash,"changed_ids":receipt.changed_ids,"invalidation_set":receipt.invalidation_set,
        "history":public.history,"operation":metadata["operation"],"record_id":metadata["record_id"],"dataset_id":dataset_id,
        "record_artifact":metadata["record_artifact"],"review_hash":metadata["review_hash"],
        "record_ref":{"id":metadata["record_id"],"sha256":metadata["record_artifact"]["sha256"],"revision_id":receipt.new_revision}}))
}

pub(crate) fn measurement_archive_commands(before: &Value, after: &Value) -> Result<(Value, Value)>
{
    let forward = archive_command(before, after)?;
    let inverse = archive_command(after, before)?;
    Ok((forward,inverse))
}

fn archive_command(before: &Value, after: &Value) -> Result<Value>
{
    let old = &before["extensions"];
    let new = &after["extensions"];
    Ok(json!({"type":"measurement.workspace.replace","payload":{
        "registry":replacement(&old[REGISTRY],&new[REGISTRY])?,
        "network":if old[NETWORK_LIBRARY] == new[NETWORK_LIBRARY] {Value::Null}
            else {replacement(&old[NETWORK_LIBRARY],&new[NETWORK_LIBRARY])?}}}))
}

fn replacement(before: &Value, after: &Value) -> Result<Value>
{
    Ok(json!({"expected_hash":canonical_hash(before)?,"replacement":after}))
}

fn reference(uri: &str, raw: &[u8]) -> Value
{
    json!({"uri":uri,"sha256":sha256(raw),"bytes":raw.len()})
}

fn uuid(value: &Value) -> Result<Uuid>
{
    serde_json::from_value(value.clone()).map_err(Into::into)
}

/// @brief UTC를 명시하는 초안 시각을 검증하고 작성자의 문자열을 유지한다.
pub(crate) fn validate_measurement_draft(input: &Value) -> Result<()>
{
    let text = input.as_str().filter(|text| text.chars().count() <= 40)
        .ok_or(Error::Schema("측정 기록 초안의 UTC 작성 시각이 필요합니다."))?;
    let offset = values::datetime_offset(text)?;
    if offset != Some(time::UtcOffset::UTC)
    {
        return Err(Error::Schema("초안 작성 시각에 명시 UTC offset이 필요합니다."));
    }
    Ok(())
}
