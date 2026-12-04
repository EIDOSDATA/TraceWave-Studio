//! @brief 고정 결과에 대한 측정 기록을 검토하고 한 개정으로 게시한다.

mod values;

use super::measurement_history::{MEASUREMENT_PROFILE, REGISTRY, RESPONSE_LIMIT, registry_rows};
use super::measurement_record::{RECORD_LIMIT, assessments, record_summary};
use super::network_import::NETWORK_LIBRARY;
use super::network_page::NetworkPage;
use super::*;
use crate::archive::MeasurementPublications;
use crate::protocol::{measurement_reference, result_pin_input, result_source_input};

const COLLECTIONS: &[&str] = &["records","alignments","comparisons"];
const REVIEW_FIELDS: &[&str] = &["expected_revision","draft_time_utc","operation","parameters"];

struct Candidate
{
    document: Value,
    preview: Value,
    files: BTreeMap<String, Vec<u8>>,
}

impl Project
{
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
        edit.changed_ids = ids.into_iter().collect();
        let scopes = ["revision","measurement","exports"].into_iter().map(str::to_owned).collect::<Vec<_>>();
        edit.invalidation_set = Some(scopes.clone());
        let metadata = json!({"operation":preview["operation"],"review_hash":preview["review_hash"],
            "record_id":preview["record_id"],"record_artifact":preview["record_artifact"],
            "draft_time_utc":input["draft_time_utc"],"engine":preview["engine"]});
        edit.native_command = Some(NativeCommand::Measurement {metadata,dataset_id:preview["dataset_id"].clone()});
        let mut history = self.edit_history().clone();
        history.record(Edit {before:expected,after:edit.revision_id,command_id:Some(edit.command_id),target:EditTarget::Archive {
            changed_ids:edit.changed_ids.clone(),undo_invalidation:scopes.clone(),redo_invalidation:scopes,
        }});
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
            let collection = match metadata["operation"].as_str()
            {
                Some("record" | "import_record") => "records",
                Some("align") => "alignments",
                Some("compare_record") => "comparisons",
                _ => return Err(Error::Integrity("측정 적용 기록의 작업 종류가 다릅니다.")),
            };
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
        values::validate_name_reason(parameters)?;
        let seed = canonical_hash(&json!({"base":base,"operation":"record","parameters":parameters,"draft_time_utc":input["draft_time_utc"]}))?;
        let id = Uuid::new_v5(&self.id(), format!("measurement:{seed}").as_bytes());

        let rows = registry_rows(&document, "records")?;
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
            Some(previous)
        };
        let previous_record = previous.as_ref().map(|opened| opened.record());
        let record = values::record(id, anchor, &input["draft_time_utc"], parameters, previous_record, &source.dataset)?;
        let registered = self.measurement_attachments(&published, None)?;
        self.verify_measurement_evidence(&record, expected, Some(&registered))?;
        let (issues, assessment) = assessments(&record, &source.dataset)?;

        let path = self.api_path()?;
        let manifest = json!({"schema":"tracewave.native-measurement-source/0.1","version":env!("CARGO_PKG_VERSION"),
            "sources":{"measurement_review.rs":sha256(include_bytes!("measurement_review.rs")),
            "measurement_review/values.rs":sha256(include_bytes!("measurement_review/values.rs")),
            "measurement_record.rs":sha256(include_bytes!("measurement_record.rs")),
            "measurement_quantity.rs":sha256(include_bytes!("measurement_quantity.rs")),
            "measurement_form.rs":sha256(include_bytes!("measurement_form.rs")),
            "result_pages.rs":sha256(include_bytes!("result_pages.rs")),
            "network_page.rs":sha256(include_bytes!("network_page.rs"))}});
        let manifest_raw = canonical_bytes(&manifest)?;
        let manifest_uri = format!("{path}/host-calculation-sources/{}.json", sha256(&manifest_raw));
        let engine = json!({"host_identity_hash":canonical_hash(&manifest)?,"host_source":reference(&manifest_uri,&manifest_raw)});
        let stored = json!({"schema":"rfad.measurement-document/0.1","record":record,
            "input":{"operation":"record","parameters":parameters,"draft_time_utc":input["draft_time_utc"],"host_engine":engine},
            "execution":null});
        let raw = canonical_bytes(&stored)?;
        if raw.len() as u64 > RECORD_LIMIT
        {
            return Err(Error::Resource("측정 기록과 원문 입력 합계가 64 KiB를 초과했습니다."));
        }
        let uri = format!("{path}/measurement/{id}/record.json");
        let artifact = reference(&uri, &raw);
        let records = registry["records"].as_array_mut().ok_or(Error::Integrity("측정 기록 목록의 형식이 다릅니다."))?;
        records.push(json!({"id":id,"name":record["name"],"artifact":artifact,"previous_record_id":record["previous_record_id"]}));
        records.sort_unstable_by(|left, right| left["id"].as_str().cmp(&right["id"].as_str()));
        if canonical_bytes(&registry)?.len() as u64 > RECORD_LIMIT
        {
            return Err(Error::Resource("측정 색인이 64 KiB를 초과했습니다."));
        }
        let replacement = json!({"registry":replacement(&document["extensions"][REGISTRY], &registry)?,"network":null});
        document["extensions"][REGISTRY] = registry;
        let document_bytes = canonical_bytes(&document)?.len();
        if document_bytes > 512 * 1024
        {
            return Err(Error::Resource("측정 기록을 포함한 프로젝트가 512 KiB를 초과했습니다."));
        }
        let files = BTreeMap::from([(uri, raw), (manifest_uri, manifest_raw)]);
        let digests = files.iter().map(|(name,raw)| (name,sha256(raw))).collect::<BTreeMap<_, _>>();
        let review_input = REVIEW_FIELDS.iter().map(|key| (*key,&input[*key])).collect::<BTreeMap<_, _>>();
        let review_hash = canonical_hash(&json!({"profile":MEASUREMENT_PROFILE,"base":base,"replacement":replacement,
            "input":review_input,"engine":engine,"files":digests}))?;
        let table = NetworkPage::decode(&source.dataset)?;
        let preview = json!({"profile":MEASUREMENT_PROFILE,"project_id":self.id(),"revision_id":expected,"operation":"record",
            "can_apply":true,"record_id":id,"record_ref":{"id":id,"sha256":artifact["sha256"],"revision_id":null},
            "record":record,"record_artifact":artifact,"dataset_id":source.source["dataset_id"],
            "descriptor":table.descriptor(&source.dataset),"page":table.page([0,0],0,201)?,
            "summary":record_summary(&record,&source.dataset,&assessment)?,"context_assessment":assessment,"issues":issues,"engine":engine,
            "changes":[{"field":"measurement","label":"시료와 교정 기록","before":previous_record.map(|old| &old["name"]),
                "after":record["name"],"original_dataset_preserved":true}],
            "source_preserved":true,"artifact_count":files.len()+1,
            "artifact_bytes":files.values().map(Vec::len).sum::<usize>()+document_bytes,"review_hash":review_hash});
        if canonical_bytes(&preview)?.len() > RESPONSE_LIMIT
        {
            return Err(Error::Resource("측정 응답이 256 KiB를 초과했습니다. 작은 페이지로 조회하십시오."));
        }
        Ok(Candidate {document,preview,files})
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
