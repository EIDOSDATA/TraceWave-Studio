//! @brief 봉인 후보를 원래 설계와 분리해 편집 사본으로 검토한다.

use super::*;
use super::expression::ParameterGraph;
use super::preview_input::{fields, identity};
use crate::project::canvas_scene::candidate_canvas_scene;
use super::storage::SweepKind;
use crate::project::network_import::{reference, sweep_value_text};
use crate::project::network_page::NetworkPage;
use unicode_casefold::UnicodeCaseFold;
use unicode_normalization::UnicodeNormalization;

const PROFILE: &str = "rfad.sweep-selection/0.1";
const ORIGIN: &str = "rfad.sweep-selection";
const LIBRARY: &str = "rfad.network-library";
const COPY_LIMIT: u64 = 16 * 1024 * 1024;
const COPY_REFERENCES: usize = 32;
const COPY_DOCUMENT_LIMIT: usize = 512 * 1024;
const ORIGIN_LIMIT: usize = 64 * 1024;
const SELECTION_SCOPES: &[&str] = &["revision","geometry","physics","network","metrics","assessment","exports"];
const SELECTION_FIELDS: &[&str] = &["expected_revision","study_id","index","definition_hash","source_pin","name","path","reason"];

struct CandidateSelection
{
    definition: Value,
    base: Value,
    selected: Value,
    overview: Value,
    record: Value,
    changes: Vec<Value>,
}

struct CopyFiles
{
    blobs: BTreeMap<String,Vec<u8>>,
    references: Vec<Value>,
}

struct PreparedSelection
{
    pub preview: Value,
    pub base: Value,
    pub adopted: Value,
    pub files: BTreeMap<String,Vec<u8>>,
    pub copies: Vec<Value>,
}

impl Project
{
    /// @brief 완료 설계 후보와 원래 수량을 조회하되 새 소유 프로젝트를 생성하지 않는다.
    pub fn sweep_selection_context(&self, data: &Value) -> Result<Value>
    {
        if !fields(data,&["study_id","index"],&[])
        {
            return Err(Error::Schema("후보 채택에는 연구와 후보 순번이 필요합니다."));
        }
        let study = identity(&data["study_id"])?;
        let ordinal = selection_index(&data["index"])?;
        let current = self.read_revision(self.head())?;
        let source = json!({"kind":"sweep","study_id":study,"index":ordinal});
        let destination = self.default_selection_path(ordinal)?;
        let name = current["metadata"]["name"].as_str().ok_or(Error::Integrity("원래 프로젝트 이름이 없습니다."))?;
        let name: String = name.chars().take(220).collect();
        let mut result = json!({"project_id":self.id(),"revision_id":self.head(),"study_id":study,"index":ordinal,
            "definition_hash":null,"source_pin":null,"calculated_ordinal":null,"source":source,"label":"연구 후보",
            "defaults":{"name":format!("{name} 후보 {}",ordinal+1),"path":destination,"reason":""},
            "eligibility":{"can_select":false,"issues":[]}});
        match self.candidate_selection(study,ordinal).and_then(|candidate| {
            self.check_selection_path(&destination)?;
            self.copy_selection_files(candidate.base.clone(),&destination)?;
            Ok(candidate)
        })
        {
            Ok(candidate) =>
            {
                result["definition_hash"] = candidate.record["definition"]["sha256"].clone();
                result["source_pin"] = candidate.overview["pin"].clone();
                result["calculated_ordinal"] = candidate.overview["calculated_ordinal"].clone();
                result["label"] = candidate.overview["label"].clone();
                result["eligibility"]["can_select"] = json!(true);
            }
            Err(error) => result["eligibility"]["issues"] = json!([selection_diagnostic(&error)]),
        }
        bounded(result)
    }

    /// @brief 원래 작업 개정, 결과 핀, 수량 변경과 새 사본의 파일 참조를 출판 전에 검토한다.
    pub fn preview_sweep_selection(&self, data: &Value) -> Result<Value>
    {
        validate_selection(data,false)?;
        let seed = canonical_hash(data)?;
        let command = Uuid::new_v5(&self.id(),format!("selection-preview:{seed}").as_bytes());
        match self.prepare_sweep_selection(data,command)
        {
            Ok(prepared) => Ok(prepared.preview),
            Err(error) => bounded(json!({"project_id":self.id(),"revision_id":self.head(),"study_id":data["study_id"],
                "index":data["index"],"can_apply":false,"review_hash":null,"issues":[selection_diagnostic(&error)]})),
        }
    }

    /// @brief 검토한 후보를 임시 프로젝트에서 한 번 적용하고 저장 개정과 영수증을 봉인한다.
    pub(crate) fn stage_sweep_selection(&self, target: &Path, data: &Value, command: Uuid, key: Uuid,
        digest: String, now: i64) -> Result<Value>
    {
        let prepared = self.prepare_sweep_selection(data,command)?;
        if prepared.preview["review_hash"] != data["review_hash"]
        {
            return Err(Error::Conflict("검토한 후보나 새 사본 입력이 변경됐습니다. 다시 검토하십시오."));
        }
        let baseline = identity(&prepared.base["revision_id"])?;
        let adopted = identity(&prepared.adopted["revision_id"])?;
        let (forward, _) = selection_archive_commands(&prepared.base,&prepared.adopted)?;
        let changed_ids: Vec<_> = forward["payload"]["parameters"].as_array()
            .expect("검증한 채택 매개변수의 보존 명령").iter().map(|row| identity(&row["id"])).collect::<Result<_>>()?;
        let scopes = SELECTION_SCOPES.iter().map(|scope| (*scope).to_owned()).collect::<Vec<_>>();
        let mut copy = Self::create(target,&prepared.base)?;
        for (uri,bytes) in prepared.files
        {
            write_immutable(&copy.root.join(uri),&bytes)?;
        }
        let mut history = History::default();
        history.record(Edit {before:baseline,after:adopted,command_id:Some(command),target:EditTarget::Archive {
            changed_ids:changed_ids.clone(),undo_changed_ids:None,undo_invalidation:scopes.clone(),redo_invalidation:scopes.clone(),
        }});
        let status = history.status();
        let edit = copy.commit_edit(prepared.adopted,PendingEdit {
            request_key:Uuid::new_v5(&command,b"sweep-selection-edit"),request_hash:digest.clone(),command_id:command,
            revision_id:adopted,changed_ids,invalidation_set:Some(scopes),history_action:None,
            native_command:Some(NativeCommand::SweepSelection {copies:json!(prepared.copies)}),public_expires_at:None,
        },history)?;
        let response = bounded(json!({"source_project_id":self.id(),"source_revision_id":self.head(),"new_project_id":copy.id(),
            "path":data["path"],"revision_id":adopted,"revision_hash":edit.revision_hash,"history":status,
            "source_pin":prepared.preview["source_pin"],"study_id":data["study_id"],"index":data["index"],"scope":"editing_copy_only"}))?;
        let mut state = copy.state.clone();
        state.saved = adopted;
        state.selection_receipts.insert(key,SelectionReceipt {source_project:self.id(),delivery:ResponseReceipt {
            digest,expires_at:now+RETENTION_SECONDS,response:response.clone(),
        }});
        copy.publish_state(state)?;
        Ok(response)
    }

    fn prepare_sweep_selection(&self, data: &Value, command: Uuid) -> Result<PreparedSelection>
    {
        let revision = identity(&data["expected_revision"])?;
        if revision != self.head()
        {
            return Err(Error::Conflict("후보를 검토한 원본 프로젝트의 현재 개정이 바뀌었습니다."));
        }
        let study = identity(&data["study_id"])?;
        let ordinal = selection_index(&data["index"])?;
        let candidate = self.candidate_selection(study,ordinal)?;
        if candidate.record["definition"]["sha256"] != data["definition_hash"]
        {
            return Err(Error::Integrity("검토한 연구 정의의 hash가 다릅니다."));
        }
        if candidate.overview["pin"] != data["source_pin"]
        {
            return Err(Error::Integrity("선택한 결과 원본의 고정 식별자가 바뀌었습니다."));
        }
        let path = data["path"].as_str().expect("검사한 사본 경로");
        self.check_selection_path(path)?;
        for key in ["name","reason"]
        {
            if data[key].as_str().unwrap_or("").trim().is_empty()
            {
                return Err(Error::Schema("새 작업 사본의 이름과 채택 사유를 입력하십시오."));
            }
        }
        let (mut base,copies) = self.copy_selection_files(candidate.base.clone(),path)?;
        let project = Uuid::new_v5(&command,b"sweep-selection-project");
        let initial = Uuid::new_v5(&command,b"sweep-selection-baseline");
        base["project_id"] = json!(project);
        base["revision_id"] = json!(initial);
        base["parent_revision_ids"] = json!([]);
        base["metadata"]["name"] = data["name"].clone();
        let mut adopted = base.clone();
        adopted["parameters"] = candidate.selected["parameters"].clone();
        let mut origin = base["extensions"].get(ORIGIN).cloned().unwrap_or_else(|| json!({"schema":PROFILE,"records":[]}));
        let records = origin["records"].as_array_mut().filter(|rows| rows.len() < 16)
            .ok_or(Error::Resource("후보 채택 이력은 최대 16개입니다."))?;
        if records.iter().any(|record| record["id"] == json!(command))
        {
            return Err(Error::Conflict("이미 원본에 기록된 후보 채택 명령 ID입니다."));
        }
        let mut snapshot = candidate.definition["snapshot"].clone();
        let uri = snapshot["artifact"]["uri"].as_str().ok_or(Error::Integrity("선택 연구의 스냅샷 경로가 없습니다."))?;
        if !uri.starts_with("projects/")
        {
            snapshot["artifact"]["uri"] = json!(format!("{}/{uri}",self.api_path()?));
        }
        let values = candidate.changes.iter().map(|row| json!({"id":row["id"],"before":row["before"],"after":row["after"]})).collect::<Vec<_>>();
        let mut record = json!({"id":command,"source_project_id":self.id(),"source_revision_id":candidate.base["revision_id"],
            "snapshot":snapshot,"definition":candidate.record["definition"],"candidate":candidate.record["candidate"],"study_id":study,
            "index":ordinal,"calculated_ordinal":candidate.overview["calculated_ordinal"],"source_pin":candidate.overview["pin"],
            "values":values,"reason":data["reason"],"scope":"editing_copy_only"});
        record["record_hash"] = json!(canonical_hash(&record)?);
        records.push(record);
        if canonical_bytes(&origin)?.len() > ORIGIN_LIMIT
        {
            return Err(Error::Resource("후보 채택 출처가 64 KiB를 초과했습니다. 과거 출처를 삭제하지 않습니다."));
        }
        adopted["extensions"][ORIGIN] = origin;
        adopted["revision_id"] = json!(Uuid::new_v5(&command,b"sweep-selection-adopted"));
        adopted["parent_revision_ids"] = json!([initial]);
        let before_bytes = canonical_bytes(&base)?.len();
        let after_bytes = canonical_bytes(&adopted)?.len();
        if before_bytes > COPY_DOCUMENT_LIMIT || after_bytes > COPY_DOCUMENT_LIMIT
        {
            return Err(Error::Resource("새 편집 사본이 원문 512 KiB 상한을 초과했습니다."));
        }
        let input = SELECTION_FIELDS.iter().map(|key| ((*key).to_owned(),data[*key].clone())).collect::<serde_json::Map<_,_>>();
        let review = canonical_hash(&json!({"profile":PROFILE,"input":input,"baseline_hash":canonical_hash(&candidate.base)?,
            "candidate_hash":candidate.record["candidate"]["sha256"],"pin":candidate.overview["pin"],
            "copy_references":copies.references,"changes":candidate.changes}))?;
        let total_bytes = copies.blobs.values().map(Vec::len).sum::<usize>() + before_bytes + after_bytes;
        let reference_bytes = copies.references.iter().filter_map(|row| row["copy"]["bytes"].as_u64()).sum::<u64>();
        let preview = bounded(json!({"project_id":self.id(),"revision_id":revision,"can_apply":true,"review_hash":review,
            "study_id":study,"index":ordinal,"source":candidate.overview["source"],"source_pin":candidate.overview["pin"],
            "label":candidate.overview["label"],"calculated_ordinal":candidate.overview["calculated_ordinal"],"changes":candidate.changes,
            "scene":candidate_canvas_scene(&candidate.selected)?,"before_scene":candidate_canvas_scene(&candidate.base)?,
            "states":candidate.overview["states"],"historical_assessments":candidate.overview["historical_assessments"],
            "numerical_details":candidate.overview["numerical_details"],
            "copy_summary":{"artifact_count":copies.references.len(),"artifact_bytes":reference_bytes,"total_bytes":total_bytes,
                "source_revision_matches_current":candidate.base["revision_id"] == json!(revision),"scope":"editing_copy_only",
                "saved_state":"adopted","undo_state":"copied_baseline"},
            "issues":[],"notice":"편집용 후보 채택입니다. 새 사본의 해석/수렴/제작/측정 검증은 별도이며 과거 합격 상태를 승계하지 않습니다."}))?;
        Ok(PreparedSelection {preview,base,adopted,files:copies.blobs,copies:copies.references})
    }

    fn candidate_selection(&self, study: Uuid, ordinal: usize) -> Result<CandidateSelection>
    {
        let entry = self.design_sweep(study)?;
        if entry.kind != SweepKind::GridSweep
        {
            return Err(Error::Unsupported("리터럴 매개변수만 변경한 설계 스윕의 완료 후보를 새 작업 사본으로 채택합니다."));
        }
        let (definition,base) = self.design_sweep_baseline(study,entry)?;
        if ordinal >= entry.count
        {
            return Err(Error::Unsupported("유효 입력으로 완료되고 복소 결과가 봉인된 후보가 필요합니다."));
        }
        let sealed = &definition["grid_input_rows"][ordinal];
        let Some(candidate) = self.read_sweep_record(study,entry,ordinal)?
            .filter(|row| row["state"] == "completed" && row["validation_status"] == "valid")
        else
        {
            return Err(Error::Unsupported("유효 입력으로 완료되고 복소 결과가 봉인된 후보가 필요합니다."));
        };
        let evidence = self.sweep_evidence(study,ordinal)?;
        let input = super::grid_preview::grid_specification(&base,&definition["specification"])?;
        let expected = super::grid_preview::saved_grid_row(&base,&input,ordinal,sealed)?;
        if candidate["indices"] != expected["indices"] || candidate["values"] != expected["values"]
            || candidate["evaluation_key"] != expected["evaluation_key"]
        {
            return Err(Error::Integrity("선택 순번의 봉인 값이 연구 정의의 정확한 행과 다릅니다."));
        }
        let mut selected = super::grid_preview::reconstructed_grid_source(&base,&sealed["derived"])?;
        let key = |document| -> Result<String> {
            Ok(canonical_hash(&json!({"profile":"rfad.sweep-evaluation/0.1","model":super::circuit_preview::physical_model(document)?,
                "settings":super::numerical_preview::numeric_key(&input.normalized["settings"]),"circuit":null,"network":null}))?)
        };
        let selected_key = key(&selected)?;
        if candidate["evaluation_key"] != selected_key || key(&evidence.document)? != selected_key
        {
            return Err(Error::Version("현재 해석한 선택 행의 물리 입력이 당시 봉인 계산 원본과 다릅니다."));
        }
        let constraints = super::target_checks::TargetChecks::inspect(&selected,&input.normalized["target_ids"])?;
        if constraints.diagnostics(identity(&selected["revision_id"])?)?.iter().any(|row| row["severity"] == "blocking")
        {
            return Err(Error::Geometry("채택할 후보가 현재 명시 제약을 통과하지 못했습니다."));
        }
        selected["revision_id"] = base["revision_id"].clone();
        selected["parent_revision_ids"] = base["parent_revision_ids"].clone();
        let changes = expected["values"].as_array().expect("확인한 설계 후보의 원래 축").iter().map(|row| {
            let id = row["id"].as_str().expect("확인한 축의 리터럴 ID");
            let parameter = &base["parameters"][id];
            let after = &row["value"];
            let mut display = parameter["quantity"].clone();
            display["display_unit"] = after["display_unit"].clone();
            Ok(json!({"id":id,"label":parameter["name"],"before":parameter["quantity"],"after":after,"unit":after["display_unit"],
                "before_display":sweep_value_text(&display)?,"after_display":sweep_value_text(after)?}))
        }).collect::<Result<Vec<_>>>()?;
        let overview = self.describe_result(&json!({"kind":"sweep","study_id":study,"index":ordinal}))?;
        Ok(CandidateSelection {definition,base,selected,overview,record:evidence.record,changes})
    }

    fn default_selection_path(&self, ordinal: usize) -> Result<String>
    {
        for attempt in 1..=1024
        {
            let path = format!("projects/후보_{}_사본_{attempt}",ordinal+1);
            match self.check_selection_path(&path)
            {
                Ok(()) => return Ok(path),
                Err(Error::Conflict(_)) => (),
                Err(error) => return Err(error),
            }
        }
        Err(Error::Resource("새 편집 사본을 배치할 수 있는 경로가 없습니다."))
    }

    fn check_selection_path(&self, path: &str) -> Result<()>
    {
        let slug = selection_slug(path)?;
        let parent = self.root.parent().ok_or(Error::Schema("새 편집 사본의 작업 영역이 없습니다."))?;
        let folded: String = slug.nfc().case_fold().collect();
        for entry in fs::read_dir(parent)?
        {
            let entry = entry?;
            if entry.file_name().to_str().is_some_and(|name| name.nfc().case_fold().collect::<String>() == folded)
            {
                return Err(Error::Conflict("새 작업 사본의 경로가 이미 존재합니다. 기존 파일은 덮어쓰지 않습니다."));
            }
        }
        Ok(())
    }

    fn copy_selection_files(&self, mut document: Value, destination: &str) -> Result<(Value,CopyFiles)>
    {
        if document["pcb"]["imports"].as_array().is_some_and(|rows| !rows.is_empty())
        {
            return Err(Error::Unsupported("PCB 수입 원본의 프로젝트 간 파일 소유권 복사는 아직 지원하지 않습니다."));
        }
        if document.get("pcb").is_some() || document["board"]["cutouts"].as_array().is_some_and(|rows| !rows.is_empty())
            || document["extensions"].get("rfad.sketch-constraints").is_some()
        {
            return Err(Error::Unsupported("PCB 가공 및 스케치 관계의 채택 화면 투영이 아직 연결되지 않았습니다."));
        }
        let conditions = crate::physical_setup::conditions::EXTENSION;
        if document["extensions"].get(conditions).is_some()
        {
            crate::physical_setup::model(&document)?;
        }
        let extensions = document["extensions"].as_object_mut().ok_or(Error::Integrity("복사할 설계 확장 목록이 없습니다."))?;
        let known = ["rfad.template-origin","rfad.precision-origin","rfad.pcb-selection","rfad.physical_setup",conditions,ORIGIN,
            LIBRARY,"rfad.solver-conditions","rfad.smart-dimensions","rfad.sketch-constraints","rfad.drawing-annotations"];
        if extensions.iter().any(|(key, value)| !known.contains(&key.as_str())
            && !crate::LengthDisplayUnit::is_view_extension(key, value))
        {
            return Err(Error::Unsupported("미지 확장의 복사 소유권을 확인할 수 없습니다."));
        }
        if extensions.get(ORIGIN).is_some_and(Value::is_null)
        {
            return Err(Error::Unsupported("기존 후보 채택 원문의 의미가 미정입니다."));
        }
        let mut copies = CopyFiles {blobs:BTreeMap::new(),references:Vec::new()};
        if let Some(library) = extensions.get_mut(LIBRARY).filter(|library| !library.is_null())
        {
            if library["schema"] != "rfad.network-library/0.1"
                || library["assessments"].as_array().is_none_or(|rows| !rows.is_empty())
            {
                return Err(Error::Unsupported("해석 원문 연결 또는 보존 평가가 있는 자료 목록의 프로젝트 간 이관은 아직 지원하지 않습니다."));
            }
            let datasets = library["datasets"].as_array_mut().ok_or(Error::Integrity("복사할 복소 자료 목록이 없습니다."))?;
            for entry in datasets
            {
                if entry["kind"] == "solver"
                {
                    return Err(Error::Unsupported("해석 원문 연결 또는 보존 평가가 있는 자료 목록의 프로젝트 간 이관은 아직 지원하지 않습니다."));
                }
                let dataset = self.read_network_source(entry)?;
                NetworkPage::decode(&dataset)?;
                if let Some(host) = dataset["provenance"].get("host_source").filter(|value| !value.is_null())
                {
                    let verified = self.registered_selection_host(host)?;
                    self.retain_selection_file(&mut copies,host,&verified,destination)?;
                }
                for key in ["dataset","normalized_hdf5","raw","diagnostics"]
                {
                    if !entry[key].is_null()
                    {
                        entry[key] = self.retain_selection_file(&mut copies,&entry[key],&entry[key],destination)?;
                    }
                }
            }
        }
        Ok((document,copies))
    }

    fn registered_selection_host(&self, source: &Value) -> Result<Value>
    {
        const HOST_LIMIT: u64 = 4 * 1024 * 1024;
        let digest = source["sha256"].as_str().filter(|hash| crate::archive::valid_digest(hash))
            .ok_or(Error::Integrity("계산 원문의 SHA-256이 유효하지 않습니다."))?;
        if !source["bytes"].as_u64().is_some_and(|size| (1..=HOST_LIMIT).contains(&size))
        {
            return Err(Error::Resource("복사할 host 계산 source는 최대 4 MiB입니다."));
        }
        let owner = self.api_path()?;
        let registered_uri = format!("{owner}/host-calculation-sources/{digest}.json");
        let copied_uri = format!("{owner}/copied-artifacts/{digest}.bin");
        let mut references = crate::archive::original_copied_source(&self.root,self.id(),source)?;
        if self.state.receipts.values().any(|record| matches!(&record.native_command,
            Some(NativeCommand::NetworkImport {engine,..} | NativeCommand::NetworkAssessment {engine,..})
                if engine["host_source"] == *source))
        {
            references.push(source.clone());
        }
        for record in self.state.receipts.values()
        {
            if let Some(NativeCommand::SweepSelection {copies}) = &record.native_command
            {
                references.extend(copies.as_array().into_iter().flatten().filter(|row| row["original_uri"] == source["uri"])
                    .map(|row| row["copy"].clone()));
            }
        }
        let expected = references.first().ok_or(Error::Integrity("원본 프로젝트 명령에 등록되지 않은 계산 원문 참조입니다."))?;
        let uri = expected["uri"].as_str();
        if references.iter().any(|reference| reference != expected) || expected["sha256"] != source["sha256"]
            || expected["bytes"] != source["bytes"] || !(uri == Some(&copied_uri) || uri == Some(&registered_uri) && expected == source)
        {
            return Err(Error::Integrity("등록된 계산 원문의 사본 매핑 또는 경로가 다릅니다."));
        }
        let bytes = self.read_artifact_reference(expected,HOST_LIMIT)?;
        let body: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Integrity("등록한 계산 원문이 JSON 객체가 아닙니다."))?;
        if !body.is_object() || canonical_bytes(&body)? != bytes
        {
            return Err(Error::Integrity("등록한 계산 원문의 구조 또는 정규 바이트가 다릅니다."));
        }
        Ok(expected.clone())
    }

    fn retain_selection_file(&self, copies: &mut CopyFiles, artifact: &Value, registered: &Value, destination: &str) -> Result<Value>
    {
        let uri = artifact["uri"].as_str().ok_or(Error::Integrity("복사할 복소 자료의 저장 경로가 없습니다."))?;
        let digest = artifact["sha256"].as_str().filter(|hash| crate::archive::valid_digest(hash))
            .ok_or(Error::Integrity("복사할 복소 자료의 해시가 유효하지 않습니다."))?;
        let file = format!("{destination}/copied-artifacts/{digest}.bin");
        let raw = self.read_artifact_reference(registered,COPY_LIMIT)?;
        let target = reference(&file,&raw);
        if let Some(old) = copies.references.iter().find(|row| row["original_uri"] == uri)
        {
            if old["copy"] != target
            {
                return Err(Error::Integrity("같은 원본 파일의 참조 해시와 크기가 다릅니다."));
            }
            return Ok(target);
        }
        if copies.references.len() >= COPY_REFERENCES
        {
            return Err(Error::Resource("사본의 자료 참조는 최대 32개입니다."));
        }
        if !copies.blobs.contains_key(&file) && copies.blobs.values().map(|bytes| bytes.len() as u64).sum::<u64>() + raw.len() as u64 > COPY_LIMIT
        {
            return Err(Error::Resource("사본의 봉인 자료는 최대 16 MiB입니다."));
        }
        copies.blobs.entry(file).or_insert(raw);
        copies.references.push(json!({"original_uri":uri,"copy":target}));
        Ok(target)
    }
}

/// @brief 읽기 검토와 적용 요청의 각각 다른 닫힌 입력 필드를 검사한다.
pub(crate) fn validate_selection(data: &Value, apply: bool) -> Result<()>
{
    let optional: &[&str] = if apply {&["review_hash","command_id"]} else {&[]};
    if !fields(data,SELECTION_FIELDS,optional)
        || apply && (!data["review_hash"].as_str().is_some_and(crate::archive::valid_digest) || identity(&data["command_id"]).is_err())
    {
        return Err(Error::Schema("후보 채택 요청의 필드가 다릅니다."));
    }
    identity(&data["expected_revision"])?;
    identity(&data["study_id"])?;
    selection_index(&data["index"])?;
    crate::protocol::result_pin_input(&data["source_pin"])?;
    if !data["definition_hash"].as_str().is_some_and(crate::archive::valid_digest)
    {
        return Err(Error::Schema("후보 검토 해시가 유효하지 않습니다."));
    }
    for (field,limit) in [("name",256),("reason",2048)]
    {
        if data[field].as_str().is_none_or(|text| text.chars().count() > limit ||
            text.chars().any(|value| value < '\u{20}' && !matches!(value,'\n' | '\t')))
        {
            return Err(Error::Schema("사본 이름/사유의 길이 또는 문자가 유효하지 않습니다."));
        }
    }
    selection_slug(data["path"].as_str().ok_or(Error::Schema("새 편집 사본의 경로가 필요합니다."))?)?;
    Ok(())
}

/// @brief 봉인된 두 개정을 대조해 공개 보존용 채택 명령과 역명령을 복원한다.
pub(crate) fn selection_archive_commands(before: &Value, after: &Value) -> Result<(Value,Value)>
{
    let old_origin = &before["extensions"][ORIGIN];
    let new_origin = &after["extensions"][ORIGIN];
    let old = if old_origin.is_null() {&[][..]} else
    {
        old_origin["records"].as_array().ok_or(Error::Integrity("원래 후보 채택 출처의 형식이 다릅니다."))?.as_slice()
    };
    let new = new_origin["records"].as_array().ok_or(Error::Integrity("새 후보 채택 출처의 형식이 다릅니다."))?;
    if new_origin["schema"] != PROFILE || new.len() != old.len()+1 || &new[..old.len()] != old
    {
        return Err(Error::Integrity("후보 채택 출처에서 마지막 기록 한 건을 확인할 수 없습니다."));
    }
    let values = new.last().and_then(|record| record["values"].as_array()).filter(|rows| (1..=8).contains(&rows.len()))
        .ok_or(Error::Integrity("후보 채택 출처의 리터럴 수량 기록이 다릅니다."))?;
    let mut forward = Vec::with_capacity(values.len());
    let mut inverse = Vec::with_capacity(values.len());
    let mut checked = before.clone();
    let mut used = BTreeSet::new();
    for row in values
    {
        let id = identity(&row["id"])?;
        let key = row["id"].as_str().expect("검증한 매개변수 UUID");
        let parameter = &before["parameters"][key];
        if !used.insert(id) || !parameter.is_object() || parameter.get("expression").is_some()
            || parameter["quantity"] != row["before"] || after["parameters"][key]["quantity"] != row["after"]
        {
            return Err(Error::Integrity("후보 채택 기록의 리터럴 수량이 두 개정과 다릅니다."));
        }
        checked["parameters"][key]["quantity"] = row["after"].clone();
        forward.push(json!({"id":id,"expected":row["before"],"replacement":row["after"]}));
        inverse.push(json!({"id":id,"expected":row["after"],"replacement":row["before"]}));
    }
    let graph = ParameterGraph::parse(&before["parameters"]).map_err(|problem| problem.into_error())?;
    graph.recalculate(&mut checked["parameters"]).map_err(|problem| problem.into_error())?;
    checked["extensions"][ORIGIN] = new_origin.clone();
    if editable_archive_hash(&checked)? != editable_archive_hash(after)?
    {
        return Err(Error::Integrity("후보 채택 수량 이외의 설계가 두 개정 사이에서 달라졌습니다."));
    }
    let command = |old: &Value,new: &Value,rows: Vec<Value>| -> Result<Value> {
        Ok(json!({"type":"sweep.selection.apply","payload":{"parameters":rows,"expected_origin_hash":canonical_hash(old)?,"origin":new}}))
    };
    Ok((command(old_origin,new_origin,forward)?,command(new_origin,old_origin,inverse)?))
}

fn selection_slug(path: &str) -> Result<&str>
{
    crate::archive::validate_path(path)?;
    path.strip_prefix("projects/").filter(|name| !name.contains('/') && path.chars().count() <= 256)
        .ok_or(Error::Schema("새 프로젝트는 projects/이름 형식의 경로가 필요합니다."))
}

fn selection_index(value: &Value) -> Result<usize>
{
    value.as_u64().filter(|value| *value < 128).map(|value| value as usize)
        .ok_or(Error::Schema("연구 후보의 순번은 0~127입니다."))
}

fn selection_diagnostic(error: &Error) -> Value
{
    let text = error.to_string();
    let (code,detail) = text.split_once(' ').unwrap_or(("E_DISK",text.as_str()));
    let mut finding = super::execution::diagnostic(code,detail);
    finding["recoverable"] = json!(!matches!(code,"E_HASH" | "E_VERSION"));
    finding
}
