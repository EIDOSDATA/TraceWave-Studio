//! @brief 봉인 원문과 현재 개정을 한 검토·적용·되돌리기 요청에 연결한다.

use super::*;
use crate::project::canvas_scene;

mod board;
mod cam;
mod fabrication;
mod kicad;
mod model;
pub(in crate::project) mod placement;
pub(super) mod scene;
mod vendor_regions;

const REVIEW_PROFILE: &str = "rfad.pcb-import-candidate/0.1";
const MAX_CANDIDATE_BYTES: usize = 512*1024;
const INVALIDATION: &[&str] = &["revision","geometry","physics","network","metrics","assessment","exports","design_checks"];
const FIELDS: &[&str] = &["upload_id","expected_revision","mapping","acknowledged_losses","reason"];

struct Prepared
{
    review: Value,
    document: Option<Value>,
    changed_ids: Vec<Uuid>,
}

struct Mapping<'a>
{
    frame: Uuid,
    layers: BTreeMap<&'a str,Option<&'a str>>,
    layer_order: Vec<&'a str>,
    nets: BTreeMap<&'a str,Option<&'a str>>,
    placement: &'a Value,
    fabrication: fabrication::Options,
}

impl Project
{
    /// @brief 명시한 대응과 실제 원문을 검토하고 프로젝트나 영수증을 쓰지 않는다.
    pub fn pcb_import_preview(&self, input: &Value) -> Result<Value>
    {
        if !fields(input,FIELDS)
        {
            return Err(Error::Schema("PCB 원문 검토의 입력 필드가 다릅니다."));
        }
        let upload = identity(&input["upload_id"])?;
        let expected = identity(&input["expected_revision"])?;
        Ok(self.prepare_pcb_import(upload,expected,input)?.review)
    }

    /// @brief 읽기와 적용에 같은 원문, 기준 개정, 영수증 확인을 적용한다.
    fn prepare_pcb_import(&self, id: Uuid, expected: Uuid, input: &Value) -> Result<Prepared>
    {
        let reason = input["reason"].as_str().filter(|reason| reason.chars().count() <= 512)
            .ok_or(Error::Schema("가져오기 이유는 512자 이하의 문장입니다."))?;
        let upload = self.state.pcb_imports.get(&id).ok_or_else(unknown_upload)?;
        if upload.status != TransferState::Sealed || upload.applied_revision.is_some()
        {
            return Err(Error::Conflict("이미 적용되었거나 적용 가능한 원문 전송이 아닙니다."));
        }
        if expected != self.head()
        {
            return Err(Error::Conflict("가져오기 기준 개정이 바뀌었습니다. 대응을 다시 검토하십시오."));
        }
        let (job,result) = upload.parse_job_id.and_then(|id| self.state.jobs.values().find(|job| job.id == id && job.state() == "completed"))
            .and_then(|job| Some((job,job.events.last()?.get("operation_result")?)))
            .ok_or(Error::Conflict("별도 parser가 완료된 원문만 검토할 수 있습니다."))?;
        let parsed = self.read_pcb_import_report(id,upload,job,result)?;
        for file in &upload.source_files
        {
            self.read_import_artifact(&file.artifact,MAX_BYTES)?;
        }
        let before = self.read_revision(expected)?;
        let mut review = json!({"profile":REVIEW_PROFILE,"project_id":self.id(),"revision_id":expected,"source_revision_id":expected,
            "operation":"import.apply","can_apply":false,"review_hash":null,"scene":null,"changes":[],"issues":[],
            "losses":review_losses(&parsed)?,"upload_id":id,"source_files":result["source_files"],"parser_report":result["report"],
            "manufacturing_verified":false,"physics_verified":false});
        let witness = source_record(id,&parsed,result);
        let candidate = witness.and_then(|record| prepare_candidate(&before,&parsed,input,reason,&review["losses"],record));
        let (document,changes) = match candidate
        {
            Ok(candidate) => candidate,
            Err(error) =>
            {
                let message = error.to_string();
                let (code,body) = message.split_once(' ').unwrap_or(("E_SCHEMA",message.as_str()));
                review["issues"] = json!([{"severity":"blocker","code":code,"message_ko":body,"details":{}}]);
                return Ok(Prepared {review,document:None,changed_ids:Vec::new()});
            }
        };
        let review_hash = canonical_hash(&json!({"candidate":changes.hash,"report":result["report"],"runtime":result["runtime"]}))?;
        review["can_apply"] = json!(true);
        review["review_hash"] = json!(review_hash);
        review["before_scene"] = scene::show(&before)?;
        review["scene"] = scene::show(&document)?;
        review["selection"] = project_selection(self.id());
        review["changes"] = json!(changes.rows);
        review["document_bytes"] = json!(canonical_bytes(&document)?.len());
        let stack = if input["mapping"]["adopt_stack"] == true
        {
            "원문 두께 및 아래 면 위치 적용, 기존 재료 유지"
        }
        else
        {
            "현재 적층 및 물성 유지"
        };
        review["conditions"] = json!({"stackup":stack,"tool_and_plating":"기록되지 않은 공구와 도금 두께는 미정",
            "zone":"명시 solid 경계만 보존; 외부 CAD refill 합격 아님"});
        if canonical_bytes(&review)?.len() > MAX_CANDIDATE_BYTES
        {
            return Err(Error::Resource("PCB 가져오기 검토 응답의 512 KiB 상한을 초과했습니다."));
        }
        Ok(Prepared {review,document:Some(document),changed_ids:changes.ids})
    }

    /// @brief 검토한 변경, 원문 적용 개정 및 요청 영수증을 같은 상태 파일에 게시한다.
    pub(crate) fn pcb_import_apply(&mut self, epoch: Uuid, key: &str, digest: String, input: &Value, now: i64) -> Result<Value>
    {
        if input.as_object().is_none_or(|fields| fields.len() != FIELDS.len()+2
            || FIELDS.iter().chain(&["command_id","review_hash"]).any(|key| !fields.contains_key(*key)))
        {
            return Err(Error::Schema("PCB 원문 적용에는 기준 개정, 검토 해시와 명시 명령이 필요합니다."));
        }
        let upload = identity(&input["upload_id"])?;
        let expected = identity(&input["expected_revision"])?;
        let command = identity(&input["command_id"])?;
        let hash = input["review_hash"].as_str().filter(|hash| crate::archive::valid_digest(hash))
            .ok_or(Error::Schema("PCB 원문 적용의 정규 SHA-256 검토 해시가 필요합니다."))?;
        let key = external_key(epoch,key)?;
        self.reject_other_response_key(key,&digest,now)?;
        if let Some(record) = self.state.receipts.get(&key)
        {
            let public = record.public.as_ref().ok_or(Error::Conflict("이미 사용한 요청 키입니다."))?;
            check_cached_request(public.expires_at,&record.request_hash,&digest,now)?;
            return apply_response(record);
        }
        if self.state.jobs.contains_key(&key)
        {
            return Err(Error::Conflict("다른 작업에 사용한 요청 키입니다."));
        }
        self.check_epoch(epoch,now)?;
        self.replay_or_check(key,command,expected,&digest)?;
        let prepared = self.prepare_pcb_import(upload,expected,input)?;
        let document = prepared.document.filter(|_| prepared.review["review_hash"] == hash)
            .ok_or(Error::Conflict("가져오기 대응/원본/검토가 변경됐거나 적용할 수 없습니다."))?;
        let revision_id = Uuid::new_v4();
        let invalidation: Vec<_> = INVALIDATION.iter().map(|scope| (*scope).to_owned()).collect();
        let mut history = self.edit_history().clone();
        history.record(Edit {before:expected,after:revision_id,command_id:Some(command),target:EditTarget::Archive {
            changed_ids:prepared.changed_ids.clone(),undo_changed_ids:None,undo_invalidation:invalidation.clone(),redo_invalidation:invalidation.clone(),
        }});
        self.commit_edit(document,PendingEdit {request_key:key,request_hash:digest,command_id:command,revision_id,
            changed_ids:prepared.changed_ids,invalidation_set:Some(invalidation),history_action:None,
            native_command:Some(NativeCommand::PcbImport {upload_id:upload,review_hash:hash.to_owned(),mapping:input["mapping"].clone(),
                acknowledged_losses:input["acknowledged_losses"].clone(),reason:input["reason"].as_str().unwrap_or_default().to_owned()}),
            public_expires_at:Some(now+RETENTION_SECONDS),
        },history)?;
        apply_response(self.state.receipts.get(&key).ok_or(Error::Integrity("PCB 원문 적용 영수증이 없습니다."))?)
    }
}

pub(super) fn apply_response(record: &ReceiptRecord) -> Result<Value>
{
    let Some(NativeCommand::PcbImport {upload_id,review_hash,..}) = &record.native_command else
    {
        return Err(Error::Conflict("다른 편집에서 사용한 원문 적용 영수증입니다."));
    };
    let receipt = &record.receipt;
    let public = record.public.as_ref().ok_or(Error::Integrity("PCB 가져오기 영수증의 유효 기간이 없습니다."))?;
    Ok(json!({"project_id":receipt.project_id,"new_revision":receipt.new_revision,"revision_hash":receipt.revision_hash,
        "changed_ids":receipt.changed_ids,"invalidation_set":receipt.invalidation_set,"history":public.history,
        "profile":PCB_IMPORT_PROFILE,"upload_id":upload_id,"review_hash":review_hash,"selection":project_selection(receipt.project_id)}))
}

struct Changes
{
    ids: Vec<Uuid>,
    rows: Vec<Value>,
    hash: String,
}

fn prepare_candidate(before: &Value, parsed: &Value, input: &Value, reason: &str, losses: &Value, mut record: Value)
    -> Result<(Value,Changes)>
{
    if before["schema_version"] != "rfad.project/0.6"
    {
        return Err(Error::Version("현재 저장 형식의 개정에 PCB 원문을 적용할 수 있습니다."));
    }
    if reason.trim().is_empty() || reason.chars().any(char::is_control)
    {
        return Err(Error::Schema("PCB 원문 반영의 이유를 명시하십시오."));
    }
    check_losses(&input["acknowledged_losses"],losses)?;
    let format = parsed["format"].as_str();
    let mapping = Mapping::parse(before,&input["mapping"],matches!(format,Some(IPC_FORMAT | ODB_FORMAT)))?;
    let records = parsed["records"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut candidate = before.clone();
    if candidate.get("pcb").is_none()
    {
        candidate["pcb"] = patch::empty_pcb();
    }
    let id = identity(&record["id"])?;
    let sources = candidate["pcb"]["imports"].as_array().ok_or(Error::Schema("PCB 원문 기록 목록이 필요합니다."))?;
    if sources.iter().any(|row| row["id"] == record["id"])
    {
        return Err(Error::Conflict("같은 수입 원문은 이미 이 프로젝트에 있습니다. 되돌리기 이력을 사용하십시오."));
    }
    if sources.len() >= MAX_UPLOADS
    {
        return Err(Error::Resource("PCB 설계에 기록한 원문 상한에 도달했습니다."));
    }
    let unbound = record.clone();
    let bindings = match (format,records)
    {
        (Some(IPC_FORMAT | ODB_FORMAT),[source]) =>
            fabrication::append(&mut candidate,&mapping,id,field(&source["path"])?,&source["data"])?,
        (Some(CAM_FORMAT | GERBER_FORMAT | XNC_FORMAT),records) => cam::append(before,&mut candidate,&mapping,id,records)?,
        (Some(BOARD_FORMAT | FOOTPRINT_FORMAT),[source]) if source["data"]["schema"] == "rfad.kicad-read/0.1" =>
            kicad::append(before,&mut candidate,&mapping,id,field(&source["path"])?,&source["data"])?,
        (_,[source]) if source["data"]["schema"] == "rfad.vendor-pattern-read/0.1" =>
            vendor_regions::append(before,&mut candidate,&mapping,id,&source["data"])?,
        _ => return Err(Error::Unsupported("이 PCB 원문의 네이티브 설계 적용은 준비되지 않았습니다.")),
    };
    if bindings.is_empty()
    {
        return Err(Error::Unsupported("편집 모델로 대응한 원본 객체가 없습니다."));
    }
    record["bindings"] = json!(bindings);
    let sources = candidate["pcb"]["imports"].as_array_mut().expect("확인한 PCB 원문 기록 목록");
    sources.push(record);
    sources.sort_by(|first,second| first["id"].as_str().cmp(&second["id"].as_str()));
    scene::verify_apertures(&candidate)?;
    if canonical_bytes(&candidate)?.len() > MAX_CANDIDATE_BYTES
    {
        return Err(Error::Resource("수입 후 프로젝트 원문이 512 KiB를 초과합니다."));
    }
    let patch = patch::build(before,&candidate,"import.apply",reason)?;
    let hash = canonical_hash(&json!({"source":canonical_hash(before)?,"parsed":canonical_hash(parsed)?,"import":unbound,
        "mapping":input["mapping"],"acknowledged_losses":input["acknowledged_losses"],"reason":reason,"patch":patch.payload}))?;
    let rows = patch.payload["changes"].as_array().expect("PCB 변경 목록").iter().map(|row| {
        let old = &row["expected"]["value"];
        let new = &row["replacement"]["value"];
        json!({"collection":row["collection"],"id":row["id"],
            "label":new["name"].as_str().unwrap_or("수입 원문"),"before":old,"after":new,
            "before_display":review_display(before,old,row["collection"].as_str()),
            "after_display":review_display(&candidate,new,row["collection"].as_str()),"unit":""})
    }).collect();
    Ok((candidate,Changes {ids:patch.changed_ids,rows,hash}))
}

/// @brief 적층 변경의 아래 면 위치와 두께를 검토에서 현재와 후보 각각 표시한다.
fn review_display(document: &Value, row: &Value, collection: Option<&str>) -> String
{
    if row.is_null()
    {
        return "없음".to_owned();
    }
    if collection == Some("stackup")
    {
        let text = |key| canvas_scene::quantity(document,&row[key],"length","mm")
            .map(|value| format!("{value:.6} mm")).unwrap_or_else(|_| "미정".to_owned());
        return format!("아래 면 {} · 두께 {}",text("z_min"),text("thickness"));
    }
    "원문 객체와 참조 보존".to_owned()
}

fn source_record(id: Uuid, parsed: &Value, result: &Value) -> Result<Value>
{
    let format = field(&parsed["format"])?;
    let records = parsed["records"].as_array().ok_or(Error::Integrity("봉인 PCB 원문의 실제 기록이 필요합니다."))?;
    let mut refs = vec![format!("parser-runtime:{}",canonical_hash(&result["runtime"])?)];
    let kind = match format
    {
        BOARD_FORMAT => "kicad_board",
        FOOTPRINT_FORMAT => "kicad_footprint",
        CAM_FORMAT | GERBER_FORMAT | XNC_FORMAT | IPC_FORMAT | ODB_FORMAT => format,
        name if vendor::formats().any(|supported| supported == name) =>
        {
            let [source] = records.as_slice() else
            {
                return Err(Error::Integrity("공급사 카드의 봉인 원문이 하나여야 합니다."));
            };
            let card = &source["data"]["card"];
            if card != &vendor::expected_card(name)?
            {
                return Err(Error::Integrity("읽은 공급사 카드와 선택한 카드가 다릅니다."));
            }
            refs.extend([field(&card["source_url"])?.to_owned(),format!("{} / {}",field(&card["revision"])?,field(&card["member"])?),
                format!("sha256:{}",field(&card["sha256"])?)]);
            "vendor_antenna"
        }
        _ => return Err(Error::Unsupported("이 PCB 원문의 네이티브 설계 적용은 준비되지 않았습니다.")),
    };
    let file_refs: Vec<_> = result["source_files"].as_array().into_iter().flatten().map(|file| &file["artifact"]).collect();
    let versions: BTreeSet<_> = records.iter().map(|record| record["data"]["version"].as_str().unwrap_or("unspecified")).collect();
    let version = versions.into_iter().collect::<Vec<_>>().join(", ");
    Ok(json!({"id":id,"format":kind,"format_version":version,"parser_profile":PCB_IMPORT_PROFILE,
        "source_files":file_refs,"report":result["report"],"bindings":[],"source_refs":refs}))
}

fn review_losses(parsed: &Value) -> Result<Vec<Value>>
{
    let sources = reception::mapping_sources(parsed)?;
    let mut losses = sources["losses"].as_array().ok_or(Error::Integrity("PCB 원문 손실 기록이 필요합니다."))?.clone();
    for loss in &mut losses
    {
        if let Some(code) = loss["original"]["code"].as_str()
            && loss["message"].as_str().is_some_and(|message| message.starts_with("원문에 보존되는 미지원 항목: "))
        {
            loss["message"] = json!(format!("원문에 보존되지만 편집 모델에서 지원하지 않는 항목: {code}"));
        }
    }
    Ok(losses)
}

fn check_losses(input: &Value, losses: &Value) -> Result<()>
{
    let required: BTreeSet<_> = losses.as_array().into_iter().flatten().filter_map(|loss| loss["id"].as_str()).collect();
    let source = input.as_array().ok_or(Error::Conflict("모든 원문 보존 손실 항목을 각각 확인하십시오."))?;
    let read: BTreeSet<_> = source.iter().filter_map(Value::as_str).collect();
    if read != required || read.len() != source.len()
    {
        return Err(Error::Conflict("모든 원문 보존 손실 항목을 각각 확인하십시오."));
    }
    Ok(())
}

impl<'a> Mapping<'a>
{
    fn parse(document: &'a Value, mapping: &'a Value, fabrication: bool) -> Result<Self>
    {
        let mut keys = vec!["board_id","frame_id","layers","nets","placement"];
        let options = if fabrication {fabrication::Options::parse(mapping,&mut keys)?} else {fabrication::Options::default()};
        if !fields(mapping,&keys)
        {
            return Err(Error::Schema("PCB 원문의 기판, 좌표계, 층·넷 및 배치 대응이 필요합니다."));
        }
        let board = identity(&mapping["board_id"])?;
        let frame = identity(&mapping["frame_id"])?;
        if document["board"]["id"] != json!(board) || document["board"]["frame_id"] != json!(frame)
        {
            return Err(Error::Conflict("현재 기판과 기판 좌표계를 명시적으로 선택하십시오."));
        }
        let allowed_layers: BTreeSet<_> = document["stackup"].as_array().into_iter().flatten()
            .filter(|row| row["role"] == "conductor").chain(document["pcb"]["artwork_layers"].as_array().into_iter().flatten())
            .filter_map(|row| row["id"].as_str()).collect();
        let allowed_nets: BTreeSet<_> = document["nets"].as_array().into_iter().flatten().filter_map(|row| row["id"].as_str()).collect();
        let layers = map_targets(&mapping["layers"],&allowed_layers,false)?;
        let layer_order = mapping["layers"].as_array().into_iter().flatten().filter_map(|row| row["source"].as_str()).collect();
        let nets = map_targets(&mapping["nets"],&allowed_nets,true)?;
        Ok(Self {frame,layers,layer_order,nets,placement:&mapping["placement"],fabrication:options})
    }

    fn layer(&self, id: &str) -> Result<&'a str>
    {
        self.layers.get(id).copied().flatten().ok_or(Error::Conflict("원본 도체층의 명시 대응이 필요합니다."))
    }

    fn net(&self, id: &str) -> Result<Option<&'a str>>
    {
        self.nets.get(id).copied().ok_or(Error::Conflict("원본 넷의 명시 대응이 필요합니다. 미연결은 null을 지정하십시오."))
    }
}

fn map_targets<'a>(value: &'a Value, allowed: &BTreeSet<&str>, nets: bool) -> Result<BTreeMap<&'a str,Option<&'a str>>>
{
    let rows = value.as_array().filter(|rows| rows.len() <= 128)
        .ok_or(Error::Resource("원본 대응은 최대 128개 목록이어야 합니다."))?;
    let mut output = BTreeMap::new();
    for row in rows
    {
        if !fields(row,&["source","target"])
        {
            return Err(Error::Schema("PCB 원문 대응의 source와 target 필드가 필요합니다."));
        }
        let source = row["source"].as_str().filter(|source| (nets || !source.trim().is_empty())
            && source.chars().count() <= 512 && !source.chars().any(char::is_control))
            .ok_or(Error::Schema("원본 대응의 문자 범위가 유효하지 않습니다."))?;
        let target = row["target"].as_str();
        if !(nets && row["target"].is_null() || target.is_some_and(|target| allowed.contains(target)))
            || output.insert(source,target).is_some()
        {
            return Err(Error::Conflict("원본 대응이 중복되거나 현재 대상이 없습니다."));
        }
    }
    Ok(output)
}

fn project_selection(id: Uuid) -> Value
{
    json!({"kind":"project","id":id})
}

fn identity(value: &Value) -> Result<Uuid>
{
    let raw = value.as_str().ok_or(Error::Schema("PCB 요청의 UUID가 필요합니다."))?;
    let id = Uuid::parse_str(raw).map_err(|_| Error::Schema("PCB 요청의 UUID가 유효하지 않습니다."))?;
    if raw != id.to_string()
    {
        return Err(Error::Schema("PCB 요청의 UUID는 정규 표기를 사용하십시오."));
    }
    Ok(id)
}

fn field(value: &Value) -> Result<&str>
{
    value.as_str().filter(|text| !text.is_empty()).ok_or(Error::Integrity("봉인된 PCB 보고서의 원문 문자열이 필요합니다."))
}

fn fields(value: &Value, keys: &[&str]) -> bool
{
    value.as_object().is_some_and(|map| map.len() == keys.len() && keys.iter().all(|key| map.contains_key(*key)))
}
