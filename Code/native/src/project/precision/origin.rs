//! @brief 정밀 편집 전후의 원본, 매개변수와 하위 명령을 한 개정에 봉인한다.

use super::*;

pub(super) const ORIGIN_BYTES: usize = 256 * 1024;
pub(super) const ORIGIN_ROWS: usize = 128;
pub(super) const EXTENSION: &str = "rfad.precision-origin";
const SCHEMA: &str = "rfad.precision-origin/0.1";

pub(super) struct Change
{
    pub document: Value,
    pub forward: Value,
    pub inverse: Value,
    pub ids: Vec<Uuid>,
    pub derived: Vec<Uuid>,
}

/// @brief 보이는 후보와 적용할 실제 원문, 의존 매개변수 및 역명령을 한 변경으로 만든다.
pub(super) fn prepare(document: &Value, input: &Value, before: &[Value], after: &[Value], engine: &Value, base_hash: &str, id: Uuid) -> Result<Change>
{
    let parameters = parameter_copies(document,before.iter().chain(after))?;
    let digest = canonical_hash(&json!({"profile":PROFILE,"base_content_hash":base_hash,"expected_revision":input["expected_revision"],
        "selection_ids":input["selection_ids"],"operation":input["operation"],"values":input["values"],
        "engine":engine,"before":before,"after":after,"parameters":parameters}))?;
    let reason = input["reason"].as_str().unwrap_or_default();
    let mut record = json!({"id":id,"base_revision":document["revision_id"],"base_content_hash":base_hash,
        "operation":input["operation"],"values":input["values"],"selection_ids":before.iter().map(|row| &row["id"]).collect::<Vec<_>>(),
        "before":before,"after":after,"parameters":parameters,"engine":engine,"review_hash":digest,"reason":reason});
    record["record_hash"] = json!(canonical_hash(&record)?);
    let payload = payload(before,after,id,&Value::Null,&record)?;
    let forward = json!({"type":COMMAND,"payload":payload});
    change(document,&forward)
}

fn payload(previous: &[Value], next: &[Value], id: Uuid, hash: &Value, record: &Value) -> Result<Value>
{
    let expected = previous.iter().map(|row| Ok(json!({"id":row["id"],"hash":canonical_hash(row)?}))).collect::<Result<Vec<_>>>()?;
    Ok(json!({"expected_objects":expected,"replacement_objects":next,"origin_id":id,"expected_origin_hash":hash,"replacement_origin":record}))
}

/// @brief 앞선 개정에 실제로 대응하는 명령을 새 사본에 적용하고 정밀 편집, 재채움 및 풋프린트 이력을 돌려준다.
pub(super) fn change(before: &Value, operation: &Value) -> Result<Change>
{
    use crate::project::design_edit::{self, copper};
    let (command,pour_replay) = copper::split(operation);
    let (command,metadata) = super::super::footprint_metadata::split(command);
    if command["type"] != COMMAND
    {
        return Err(Error::Unsupported("정밀 편집의 보존 명령이 아닙니다."));
    }
    let mut document = before.clone();
    document["schema_version"] = json!("rfad.project/0.6");
    let (mut ids,inverse) = apply_payload(&mut document,&command["payload"])?;
    copper::update_explicit_members(&mut document,&command["payload"],&inverse["payload"])?;
    let mut derived = design_edit::propagate_connected_pattern(before,&mut document)?;
    let inputs = [ids.as_slice(),derived.as_slice()].concat();
    let mut refill = if let Some(restoration) = pour_replay
    {
        copper::replay(before,&mut document,restoration)?;
        copper::FillHistory::default()
    }
    else
    {
        copper::propagate(before,&mut document,copper::Trigger::Geometry(&inputs))?
    };
    derived.append(&mut refill.changed);
    let reverse_metadata = super::super::footprint_metadata::update(before,&mut document,metadata)?;
    if document.get("pcb").is_some()
    {
        super::super::pcb_features::validate_document(&document)?;
    }
    design_edit::check_count(&document,"geometry")?;
    super::super::constraints::validate(&document)?;
    ids.extend(super::super::footprint_metadata::changed_ids(&reverse_metadata)?);
    for id in &derived
    {
        if !ids.contains(id)
        {
            ids.push(*id);
        }
    }
    let inverse = copper::command(super::super::footprint_metadata::command(inverse,reverse_metadata.clone()),refill.inverse);
    let forward = copper::command(super::super::footprint_metadata::command(command.clone(),
        super::super::footprint_metadata::inverse(&reverse_metadata)),refill.forward);
    Ok(Change {document,forward,inverse,ids,derived})
}

fn apply_payload(document: &mut Value, raw: &Value) -> Result<(Vec<Uuid>,Value)>
{
    if !exact(raw,&["expected_objects","replacement_objects","origin_id","expected_origin_hash","replacement_origin"])
    {
        return Err(Error::Schema("정밀 편집 원본의 교체 필드가 다릅니다."));
    }
    let expected = raw["expected_objects"].as_array().filter(|items| (1..=MAX_SELECTION).contains(&items.len()))
        .ok_or(Error::Resource("정밀 편집에서 교체할 원본은 1~16개입니다."))?;
    let mut previous = Vec::new();
    let mut ids = Vec::new();
    for item in expected
    {
        let id = identity(&item["id"])?;
        let existing = object(rows(&document["geometry"]),&item["id"])
            .ok_or(Error::Conflict("검토한 정밀 편집의 현재 원본이 없습니다."))?;
        if !exact(item,&["id","hash"]) || item["hash"] != canonical_hash(existing)? || ids.contains(&id)
        {
            return Err(Error::Conflict("변경 대상의 현재 원본과 검토 사본이 다릅니다."));
        }
        ids.push(id);
        previous.push(existing.clone());
    }
    let extent = &document["extensions"][EXTENSION];
    let id = identity(&raw["origin_id"])?;
    let mut records = rows(&extent["records"]).to_vec();
    if !extent.is_null()
    {
        check_origins(extent)?;
    }
    let prior = object(&records,&raw["origin_id"]).cloned().unwrap_or(Value::Null);
    let replacement = &raw["replacement_origin"];
    if raw["expected_origin_hash"] != prior["record_hash"] || replacement.is_null() == prior.is_null()
    {
        return Err(Error::Conflict("정밀 편집 출처의 현재 상태와 교체 대상이 다릅니다."));
    }
    let originals = object_rows(&raw["replacement_objects"])?;
    let witness = if replacement.is_null() { &prior } else { replacement };
    let (expected_before,expected_after) = if replacement.is_null() {(originals,previous.as_slice())} else {(previous.as_slice(),originals)};
    check_record(witness)?;
    if witness["id"] != json!(id) || witness["before"] != json!(expected_before) || witness["after"] != json!(expected_after)
    {
        return Err(Error::Integrity("정밀 출처가 실제 정방향·역방향 변경을 재현하지 않습니다."));
    }
    let removing = ids.iter().copied().collect::<BTreeSet<_>>();
    let preserved = rows(&document["geometry"]).iter().filter(|item|
        !item["id"].as_str().and_then(|id| Uuid::parse_str(id).ok()).is_some_and(|id| removing.contains(&id)))
        .cloned().collect::<Vec<_>>();
    let mut geometry = preserved;
    for item in originals
    {
        let new_id = identity(&item["id"])?;
        if object(&geometry,&item["id"]).is_some() || !removing.contains(&new_id)
            && (super::super::parameter_edit::occupied(document,item["id"].as_str().unwrap_or_default())
                || document["parameters"].get(item["id"].as_str().unwrap_or_default()).is_some())
        {
            return Err(Error::Conflict("정밀 편집 결과 ID가 저장된 객체와 충돌합니다."));
        }
        if !ids.contains(&new_id)
        {
            ids.push(new_id);
        }
        geometry.push(item.clone());
    }
    geometry.sort_by(|left,right| left["id"].as_str().cmp(&right["id"].as_str()));
    document["geometry"] = json!(geometry);
    records.retain(|row| row["id"] != raw["origin_id"]);
    if !replacement.is_null()
    {
        records.push(replacement.clone());
    }
    if records.is_empty()
    {
        document["extensions"].as_object_mut().ok_or(Error::Integrity("프로젝트 확장 원본이 없습니다."))?.remove(EXTENSION);
    }
    else
    {
        records.sort_by(|left,right| left["id"].as_str().cmp(&right["id"].as_str()));
        let extent = json!({"schema":SCHEMA,"records":records});
        check_origins(&extent)?;
        document["extensions"][EXTENSION] = extent;
    }
    let inverse = payload(originals,&previous,id,&replacement["record_hash"],&prior)?;
    Ok((ids,json!({"type":COMMAND,"payload":inverse})))
}

fn object_rows(value: &Value) -> Result<&[Value]>
{
    let items = value.as_array().filter(|items| (1..=MAX_SELECTION).contains(&items.len()))
        .ok_or(Error::Resource("정밀 편집의 원본 사본은 1~16개입니다."))?;
    let mut seen = BTreeSet::new();
    for item in items
    {
        if !seen.insert(identity(&item["id"])?)
        {
            return Err(Error::Conflict("정밀 편집 사본의 ID가 중복되었습니다."));
        }
    }
    Ok(items)
}

fn check_origins(value: &Value) -> Result<()>
{
    let records = value["records"].as_array().filter(|items| (1..=ORIGIN_ROWS).contains(&items.len()))
        .ok_or(Error::Resource("정밀 편집 출처 사본은 1~128개입니다."))?;
    if !exact(value,&["schema","records"]) || value["schema"] != SCHEMA || canonical_bytes(value)?.len() > ORIGIN_BYTES
    {
        return Err(Error::Resource("정밀 편집 출처의 형식이나 256 KiB 보존 한도를 확인하십시오."));
    }
    let mut last = None;
    for record in records
    {
        check_record(record)?;
        let id = identity(&record["id"])?;
        if last.is_some_and(|previous| previous >= id)
        {
            return Err(Error::Conflict("정밀 편집 출처 ID가 중복되었거나 UUID 순서가 아닙니다."));
        }
        last = Some(id);
    }
    Ok(())
}

fn check_record(record: &Value) -> Result<()>
{
    const FIELDS: &[&str] = &["id","base_revision","base_content_hash","operation","values","selection_ids","before","after",
        "parameters","engine","review_hash","reason","record_hash"];
    if !exact(record,FIELDS) || !record["values"].is_object() || !record["engine"].is_object()
    {
        return Err(Error::Schema("정밀 편집 출처의 원래 필드가 다릅니다."));
    }
    identity(&record["id"])?;
    identity(&record["base_revision"])?;
    let before = object_rows(&record["before"])?;
    object_rows(&record["after"])?;
    let mut unsealed = record.clone();
    unsealed.as_object_mut().expect("정밀 편집 원본 객체").remove("record_hash");
    if record["record_hash"] != canonical_hash(&unsealed)? || record["selection_ids"] != json!(before.iter().map(|row| &row["id"]).collect::<Vec<_>>())
    {
        return Err(Error::Integrity("정밀 편집 출처의 해시 또는 선택 순서가 다릅니다."));
    }
    let parameters = record["parameters"].as_object().filter(|map| map.len() <= ORIGIN_ROWS)
        .ok_or(Error::Resource("의존 매개변수 사본 상한을 초과했습니다."))?;
    if parameters.iter().any(|(id,row)| row["id"] != id.as_str())
    {
        return Err(Error::Integrity("정밀 편집의 의존 매개변수 ID가 다릅니다."));
    }
    Ok(())
}

fn parameter_copies<'a>(document: &Value, objects: impl Iterator<Item=&'a Value>) -> Result<Value>
{
    fn discover<'a>(value: &'a Value, pending: &mut Vec<&'a Value>)
    {
        if exact(value,&["parameter_id"])
        {
            pending.push(&value["parameter_id"]);
        }
        else if let Some(map) = value.as_object()
        {
            for item in map.values()
            {
                discover(item,pending);
            }
        }
        else
        {
            for item in rows(value)
            {
                discover(item,pending);
            }
        }
    }
    let mut pending = Vec::new();
    for row in objects
    {
        discover(row,&mut pending);
    }
    let mut copies = serde_json::Map::new();
    while let Some(raw) = pending.pop()
    {
        let id = identity(raw)?.to_string();
        if copies.contains_key(&id)
        {
            continue;
        }
        let record = document["parameters"].get(id.as_str())
            .ok_or(Error::Conflict("정밀 편집 대상의 의존 매개변수가 없습니다."))?;
        pending.extend(rows(&record["expression"]["dependencies"]));
        copies.insert(id,record.clone());
    }
    Ok(Value::Object(copies))
}
