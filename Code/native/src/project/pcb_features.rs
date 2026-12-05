//! @brief 기판 가공·제조·부품 원본의 공개 조회와 검토, 적용 영수증을 연결한다.

use super::{design_edit::copper, pcb_import, *};

mod candidate;
mod form;
mod validation;
pub(super) use validation::document as validate_document;

pub(crate) const PROFILE: &str = "rfad.pcb-features-editor/0.1";
pub(crate) const GET: &str = "pcb.features.get";
pub(crate) const PREVIEW: &str = "pcb.features.preview";
pub(crate) const APPLY: &str = "pcb.features.apply";
pub(crate) const RECEIPT: &str = "pcb.features.receipt";

const COMMAND: &str = "pcb.features.replace";
const MAX_INPUT: usize = 256 * 1024;
const MAX_DTO: usize = 384 * 1024;
const CHANGE_FIELDS: &[&str] = &["expected_revision", "operation", "values", "reason"];
const INVALIDATION: &[&str] = &[
    "revision", "geometry", "physics", "network", "metrics", "assessment", "exports", "design_checks",
];

#[derive(Clone, Copy, PartialEq, Eq)]
struct Section
{
    name: &'static str,
    parent: &'static str,
    collection: &'static str,
    path: &'static str,
    label: &'static str,
    limit: usize,
}

const SECTIONS: [Section; 6] = [
    Section {name: "cutout", parent: "board", collection: "cutouts", path: "board.cutouts", label: "기판 내부 절삭", limit: 16},
    Section {name: "hole", parent: "pcb", collection: "holes", path: "pcb.holes", label: "관통 홀과 슬롯", limit: 64},
    Section {name: "footprint", parent: "pcb", collection: "footprints", path: "pcb.footprints", label: "풋프린트", limit: 32},
    Section {name: "artwork_layer", parent: "pcb", collection: "artwork_layers", path: "pcb.artwork_layers", label: "제조 이미지 층", limit: 4},
    Section {name: "aperture", parent: "pcb", collection: "apertures", path: "pcb.apertures", label: "마스크 및 페이스트 개구", limit: 128},
    Section {name: "keepout", parent: "pcb", collection: "keepouts", path: "pcb.keepouts", label: "금지 영역", limit: 64},
];

impl Section
{
    fn parse(name: &Value) -> Result<Self>
    {
        SECTIONS.into_iter().find(|section| name == section.name)
            .ok_or_else(|| Error::Unsupported("지원하지 않는 PCB 편집 종류입니다.").at_field("section"))
    }

    fn records(self, document: &Value) -> &[Value]
    {
        rows(&document[self.parent][self.collection])
    }
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn exact(value: &Value, keys: &[&str]) -> bool
{
    value.as_object().is_some_and(|items| items.len() == keys.len() && keys.iter().all(|key| items.contains_key(*key)))
}

fn identifier(value: &Value) -> Result<Uuid>
{
    Ok(serde_json::from_value(value.clone())?)
}

fn bounded(value: Value) -> Result<Value>
{
    if canonical_bytes(&value)?.len() > MAX_DTO
    {
        return Err(Error::Resource("PCB 편집 응답의 384 KiB 상한을 초과했습니다.").at_field("response"));
    }
    Ok(value)
}

fn limited_input(value: &Value) -> Result<()>
{
    if canonical_bytes(value)?.len() > MAX_INPUT
    {
        return Err(Error::Resource("PCB 편집 입력이 256 KiB를 초과했습니다.").at_field("input"));
    }
    Ok(())
}

fn operations() -> impl Iterator<Item = (Section, &'static str, &'static str)>
{
    SECTIONS.into_iter().flat_map(|section|
    {
        let extra = [("place", "배치"), ("member_edit", "멤버 편집"), ("detach", "그룹 해제")];
        [("set", "저장"), ("remove", "삭제")].into_iter().chain(extra.into_iter().take(if section.name == "footprint" { 3 } else { 0 }))
            .map(move |(action,label)| (section, action, label))
    })
}

fn limits() -> Value
{
    let mut values = json!({"imports": 16});
    for section in SECTIONS
    {
        values[section.collection] = json!(section.limit);
    }
    values
}

/// @brief 공개 클라이언트가 실제 지원하는 작업과 원문 한계를 발견하게 한다.
pub(crate) fn capabilities() -> Value
{
    let mut names = operations().map(|(section,action,_)| format!("{}.{action}",section.name)).collect::<Vec<_>>();
    names.sort();
    json!({"profile":PROFILE,"project_schema":"rfad.project/0.6","operations":names,"limits":limits(),
        "preview_required":true,"atomic_apply":true,"solver_mechanical_supported":false,
        "solver_mechanical_scope":"uncut_rectangular_pcb","manufacturing_verified":false,"measurement_verified":false})
}

pub(super) fn owner_map(document: &Value) -> BTreeMap<(&str, &str), &Value>
{
    rows(&document["pcb"]["footprints"]).iter().flat_map(|owner|
    {
        rows(&owner["members"]).iter().filter_map(|row| Some(((row["collection"].as_str()?, row["id"].as_str()?), &owner["id"])))
    }).collect()
}

fn object<'a>(records: &'a [Value], id: &Value) -> Option<&'a Value>
{
    records.iter().find(|row| row["id"] == *id)
}

fn selection(document: &Value, section: Section, input: &Value) -> Value
{
    let id = input.get("id").unwrap_or(&input["record"]["id"]);
    if object(section.records(document), id).is_some()
    {
        return json!({"kind": section.name, "id": id});
    }
    json!({"kind": "project", "id": document["project_id"]})
}

impl Project
{
    /// @brief 기존 개정에서 기판 편집 폼을 읽는다.
    pub(crate) fn public_pcb_features_get(&self, input: &Value) -> Result<Value>
    {
        limited_input(input)?;
        let source = self.pcb_feature_revision(input)?;
        form::view(&source,input)
    }

    /// @brief 원본을 쓰기 전에 기판 편집의 실제 변경과 차단 근거를 반환한다.
    pub(crate) fn public_pcb_features_preview(&self, input: &Value) -> Result<Value>
    {
        limited_input(input)?;
        let (section,action) = candidate::change_input(input,false)?;
        let source = self.pcb_feature_revision(input)?;
        Ok(candidate::prepare(&source,input,section,action)?.review)
    }

    /// @brief 같은 검토 대상으로 만든 개정·역명령·영수증을 같은 프로젝트 상태에 게시한다.
    pub(crate) fn public_pcb_features_apply(&mut self, epoch: Uuid, key: &str, digest: String, input: &Value, now: i64) -> Result<Value>
    {
        limited_input(input)?;
        let (section,action) = candidate::change_input(input,true)?;
        let expected = identifier(&input["expected_revision"])?;
        let command = identifier(&input["command_id"])?;
        let review_hash = input["review_hash"].as_str().filter(|hash| crate::archive::valid_digest(hash))
            .ok_or_else(|| Error::Integrity("PCB 적용에는 검토 해시가 필요합니다.").at_field("review_hash"))?;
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
            return Err(Error::Conflict("같은 키를 다른 요청에서 사용했습니다."));
        }
        self.check_epoch(epoch,now)?;
        self.replay_or_check(key,command,expected,&digest)?;
        let before = self.pcb_feature_revision(input)?;
        let prepared = candidate::prepare(&before,input,section,action)?;
        let mut document = prepared.document.filter(|_| prepared.review["review_hash"] == review_hash)
            .ok_or_else(|| Error::Conflict("PCB 후보가 바뀌었거나 적용할 수 없습니다. 다시 검토하십시오.").at_field("review_hash"))?;
        let mut changed_ids = prepared.changed_ids;
        let derived = copper::propagate(&before,&mut document,copper::Trigger::Pcb(&changed_ids))?;
        if !derived.changed.is_empty()
        {
            validation::document(&document)?;
            for id in derived.changed
            {
                if !changed_ids.contains(&id)
                {
                    changed_ids.push(id);
                }
            }
        }
        let forward = copper::command(prepared.forward,derived.forward);
        let inverse = copper::command(prepared.inverse,derived.inverse);
        let revision_id = Uuid::new_v4();
        let invalidation = INVALIDATION.iter().map(|scope| (*scope).to_owned()).collect::<Vec<_>>();
        let mut history = self.edit_history().clone();
        history.record(Edit {before:expected,after:revision_id,command_id:Some(command),target:EditTarget::Archive {
            changed_ids:changed_ids.clone(),undo_changed_ids:None,undo_invalidation:invalidation.clone(),redo_invalidation:invalidation.clone(),
        }});
        let editor = json!({"operation":input["operation"],"input":input["values"],"reason":input["reason"],"review_hash":review_hash});
        let migration = (before["schema_version"] != document["schema_version"]).then(||
            json!({"from":before["schema_version"],"to":document["schema_version"],"original_revision":expected}));
        self.commit_edit(document,PendingEdit {request_key:key,request_hash:digest,command_id:command,revision_id,
            changed_ids,invalidation_set:Some(invalidation),history_action:None,public_expires_at:Some(now+RETENTION_SECONDS),
            native_command:Some(NativeCommand::PcbFeatures {forward,inverse,editor,
                schema_migration:migration,selection:prepared.review["selection"].clone()}),
        },history)?;
        apply_response(self.state.receipts.get(&key).ok_or(Error::Integrity("PCB 적용 영수증이 원자 기록에 없습니다."))?)
    }

    /// @brief 만료와 미해결을 구별하며 같은 도구의 저장 결과만 복구한다.
    pub(crate) fn public_pcb_features_receipt(&self, key: Uuid, now: i64) -> Result<Value>
    {
        if self.response_receipt(key).is_some() || self.state.jobs.contains_key(&key)
        {
            return Err(Error::Conflict("다른 요청의 영수증입니다.").at_field("request_key"));
        }
        let (status,response) = match self.state.receipts.get(&key)
        {
            Some(record) if !matches!(record.native_command,Some(NativeCommand::PcbFeatures {..})) =>
                return Err(Error::Conflict("다른 편집의 영수증입니다.").at_field("request_key")),
            Some(record) if record.public.as_ref().is_some_and(|public| public.expires_at > now) => ("found",apply_response(record)?),
            Some(_) => ("expired",Value::Null),
            None => ("unresolved",Value::Null),
        };
        Ok(json!({"project_id":self.id(),"authoritative":true,"status":status,"response":response,"may_resubmit":false}))
    }

    fn pcb_feature_revision(&self, input: &Value) -> Result<Value>
    {
        let expected = identifier(&input["expected_revision"])?;
        if expected != self.head()
        {
            return Err(Error::Conflict("PCB 편집 기준 개정이 변경됐습니다.").at_field("expected_revision"));
        }
        self.read_revision(expected)
    }
}

fn apply_response(record: &ReceiptRecord) -> Result<Value>
{
    let (Some(NativeCommand::PcbFeatures {editor,selection,schema_migration,..}), Some(public)) = (&record.native_command,&record.public)
    else
    {
        return Err(Error::Conflict("이미 다른 편집에서 사용한 영수증입니다.").at_field("request_key"));
    };
    let receipt = &record.receipt;
    let mut response = json!({"project_id":receipt.project_id,"new_revision":receipt.new_revision,"revision_hash":receipt.revision_hash,
        "changed_ids":receipt.changed_ids,"invalidation_set":receipt.invalidation_set,"history":public.history,"profile":PROFILE,
        "review_hash":editor["review_hash"],"selection":selection});
    if let Some(migration) = schema_migration
    {
        response["schema_migration"] = migration.clone();
    }
    Ok(response)
}

/// @brief ZIP에 쓸 당시 레코드 변경과 역명령이 실제 개정 쌍을 재현하는지 확인한다.
pub(crate) fn archive_commands(before: &Value, after: &Value, forward: &Value, inverse: &Value) -> Result<(Value,Value)>
{
    let first = archive_document(before,forward)?;
    let mut previous = archive_document(after,inverse)?;
    previous["schema_version"] = before["schema_version"].clone();
    if editable_archive_hash(&first)? != editable_archive_hash(after)? || editable_archive_hash(&previous)? != editable_archive_hash(before)?
    {
        return Err(Error::Integrity("PCB 개정 쌍과 당시의 정방향·역방향 레코드가 다릅니다."));
    }
    Ok((forward.clone(),inverse.clone()))
}

fn archive_document(before: &Value, operation: &Value) -> Result<Value>
{
    let (command,patches) = copper::split(operation);
    if command["type"] != COMMAND
    {
        return Err(Error::Integrity("PCB 원문 교체의 보존 명령이 필요합니다."));
    }
    let mut document = pcb_import::patch::apply(before,&command["payload"])?;
    if let Some(patches) = patches
    {
        copper::replay(before,&mut document,patches)?;
    }
    Ok(document)
}
