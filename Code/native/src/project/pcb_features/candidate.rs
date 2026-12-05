//! @brief 직전 설계에서 공개 PCB 작업의 변경 사본과 해시를 만든다.

use super::*;

mod placement;

pub(super) struct Prepared
{
    pub review: Value,
    pub document: Option<Value>,
    pub forward: Value,
    pub inverse: Value,
    pub changed_ids: Vec<Uuid>,
}

pub(super) fn change_input(input: &Value, apply: bool) -> Result<(Section, &str)>
{
    let mut keys = CHANGE_FIELDS.to_vec();
    if apply
    {
        keys.extend(["command_id","review_hash"]);
    }
    if !exact(input,&keys)
    {
        return Err(Error::Schema("PCB 미리보기·적용의 입력 필드가 다릅니다."));
    }
    let operation = input["operation"].as_str().and_then(|name| name.split_once('.'))
        .and_then(|(name,action)| operations().find(|(section,offered,_)|section.name == name && *offered == action))
        .ok_or_else(|| Error::Unsupported("지원하지 않는 PCB 작업 또는 입력입니다.").at_field("operation"))?;
    if !input["values"].is_object()
    {
        return Err(Error::Unsupported("지원하지 않는 PCB 작업 또는 입력입니다.").at_field("operation"));
    }
    if input["reason"].as_str().is_none_or(|reason| reason.chars().count() > 512 || reason.contains('\0'))
    {
        return Err(Error::Schema("PCB 작업 사유는 512자 이하여야 합니다.").at_field("reason"));
    }
    Ok((operation.0,operation.1))
}

/// @brief 입력과 실제 원문의 차이를 둘 다 봉인하여 변경 전에 재검토할 수 있게 한다.
pub(super) fn prepare(before: &Value, input: &Value, section: Section, action: &str) -> Result<Prepared>
{
    let values = &input["values"];
    let operation = input["operation"].as_str().unwrap_or_default();
    let reason = input["reason"].as_str().unwrap_or_default();
    let mut review = json!({"profile":PROFILE, "project_id":before["project_id"], "revision_id":before["revision_id"],
        "source_revision_id":before["revision_id"], "operation":operation, "manufacturing_verified":false, "measurement_verified":false,
        "can_apply":false, "review_hash":null, "scene":null, "changes":[], "issues":[]});
    let build = || -> Result<_>
    {
        let candidate = mutate(before,section,action,values)?;
        validation::document(&candidate)?;
        if canonical_bytes(&candidate)?.len() > 512 * 1024
        {
            return Err(Error::Resource("PCB 원문을 포함한 프로젝트가 512 KiB를 초과했습니다.").at_field("record"));
        }
        if reason.trim().is_empty()
        {
            return Err(Error::Schema("PCB 작업 사유를 명시하십시오.").at_field("pcb.command.reason"));
        }
        let patch = pcb_import::patch::build(before,&candidate,operation,reason).map_err(|error| match error
        {
            Error::Unsupported(_) => Error::Resource("PCB 변경 원문이 하나 이상 필요합니다.").at_field("pcb.command"),
            other => other,
        })?;
        let inverse = pcb_import::patch::build(&candidate,before,"history.restore",reason)?;
        Ok((candidate,patch,inverse))
    };
    let (candidate,forward,inverse) = match build()
    {
        Ok(prepared) => prepared,
        Err(error) =>
        {
            review["issues"] = json!([issue(error)]);
            return Ok(Prepared {review:bounded(review)?,document:None,forward:Value::Null,inverse:Value::Null,changed_ids:Vec::new()});
        }
    };
    let digest = canonical_hash(&json!({"profile":PROFILE, "source":canonical_hash(before)?,
        "input":{"expected_revision":input["expected_revision"],"operation":operation,"values":values,"reason":reason},"patch":forward.payload}))?;
    let mut changes = Vec::new();
    let mut changed_ids = Vec::with_capacity(forward.changed_ids.len());
    for change in rows(&forward.payload["changes"])
    {
        changed_ids.push(identifier(&change["id"])?);
        let old = &change["expected"]["value"];
        let new = &change["replacement"]["value"];
        let name = if new.is_null() { &old["name"] } else { &new["name"] };
        changes.push(json!({"collection":change["collection"],"id":change["id"],"label":name.as_str().unwrap_or("원본 도체"),
            "before":old,"after":new,"before_display":summary(before,old)?,"after_display":summary(&candidate,new)?,"unit":""}));
    }
    review["changes"] = json!(changes);
    review["before_scene"] = pcb_import::candidate_scene(before)?;
    review["scene"] = pcb_import::candidate_scene(&candidate)?;
    review["selection"] = selection(&candidate,section,values);
    review["missing_fields"] = json!(form::missing_fields(values,"record"));
    review["document_bytes"] = json!(canonical_bytes(&candidate)?.len());
    review["can_apply"] = json!(true);
    review["review_hash"] = json!(digest);
    Ok(Prepared {review:bounded(review)?,document:Some(candidate),
        forward:json!({"type":COMMAND,"payload":forward.payload}),inverse:json!({"type":COMMAND,"payload":inverse.payload}),
        changed_ids})
}

fn issue(error: Error) -> Value
{
    let details = match &error
    {
        Error::Diagnostic {details,..} => details.clone(),
        Error::FieldContext {path,..} => json!({"field_path":path}),
        _ => json!({"field_path":"values"}),
    };
    let message = error.to_string();
    let (code,text) = message.split_once(' ').unwrap_or(("E_SCHEMA",message.as_str()));
    json!({"severity":"blocker","code":code,"message_ko":text,"details":details})
}

fn summary(document: &Value, row: &Value) -> Result<String>
{
    if row.is_null()
    {
        return Ok("없음".to_owned());
    }
    let mut description = Vec::new();
    describe(document,row.get("shape").unwrap_or(row),"값",&mut description)?;
    if row.get("members").is_some()
    {
        description.push(format!("멤버 {}개, 핀 {}개",rows(&row["members"]).len(),rows(&row["pins"]).len()));
    }
    if let Some(state) = row["use_state"].as_str()
    {
        description.push(match state {"used" => "사용", "not_used" => "사용 안 함", _ => "사용 여부 미정"}.to_owned());
    }
    if description.is_empty()
    {
        return Ok("원문 객체와 참조 보존".to_owned());
    }
    Ok(description.join(" / "))
}

fn describe(document: &Value, value: &Value, name: &str, description: &mut Vec<String>) -> Result<()>
{
    if value.get("value_si").is_some() || exact(value,&["parameter_id"])
    {
        let view = form::describe_quantity(document,value)?;
        let text = view["text"].as_str().unwrap_or_default();
        let unit = view["unit"].as_str().unwrap_or_default();
        description.push(if text.is_empty() { format!("{name}: 미정") } else { format!("{name}: {text} {unit}") });
    }
    else if let Some(fields) = value.as_object()
    {
        for (key,item) in fields
        {
            let label = match key.as_str()
            {
                "center" => "중심", "diameter" => "완성 지름", "size" => "크기", "finished_length" => "완성 길이",
                "finished_width" => "완성 폭", "rotation" => "회전", "thickness" => "도금 두께", "tool_diameter" => "공구 지름",
                "origin" if exact(value,&["origin","rotation","side"]) => "배치 기준",
                "margin" => "여유값", "size_ratio" => "부가 비율",
                "plating" | "definition" | "placement" => name,
                _ => continue,
            };
            describe(document,item,label,description)?;
        }
    }
    else if let Some(values) = value.as_array().filter(|items| items.len() <= 2 && items.iter().all(Value::is_object))
    {
        for (item,axis) in values.iter().zip(["X","Y"])
        {
            describe(document,item,&format!("{name} {axis}"),description)?;
        }
    }
    Ok(())
}

fn mutate(before: &Value, section: Section, action: &str, values: &Value) -> Result<Value>
{
    if before["board"].is_null()
    {
        return Err(Error::Conflict("PCB 편집에는 기판 원본이 필요합니다.").at_field("board"));
    }
    let mut document = before.clone();
    document["schema_version"] = json!("rfad.project/0.6");
    let owners = owner_map(before);
    match action
    {
        "set" => set(&mut document,section,values,&owners)?,
        "remove" => remove(&mut document,section,values,&owners)?,
        "detach" =>
        {
            check_values(values,&["id"])?;
            erase(&mut document,section.parent,section.collection,&values["id"])?;
        }
        "place" =>
        {
            check_values(values,&["id","placement"])?;
            placement::apply(&mut document,values)?;
        }
        "member_edit" => edit_members(before,&mut document,section,values)?,
        _ => unreachable!(),
    }
    Ok(document)
}

fn check_values(value: &Value, keys: &[&str]) -> Result<()>
{
    if !exact(value,keys)
    {
        return Err(Error::Schema("PCB 작업에서 확인해야 하는 원문 필드가 다릅니다.").at_field("values"));
    }
    Ok(())
}

fn protected(old: Option<&Value>, row: &Value) -> Result<()>
{
    let edited = match old
    {
        None => !row["origin"].is_null() || row.get("edit_state").is_some_and(|value| value != "custom"),
        Some(old) => row.get("origin") != old.get("origin") || row.get("edit_state") != old.get("edit_state"),
    };
    if edited
    {
        return Err(Error::Conflict("수입 출처와 수정 상태는 원본 처리 서비스가 보존합니다.").at_field("record.origin"));
    }
    Ok(())
}

fn guard_owner(owners: &BTreeMap<(&str, &str), &Value>, section: Section, id: &Value, field: &'static str) -> Result<()>
{
    identifier(id)?;
    if owners.contains_key(&(section.collection,id.as_str().unwrap_or_default()))
    {
        return Err(Error::Conflict("소유 객체는 풋프린트 멤버 편집에서 변경하십시오.").at_field(field));
    }
    Ok(())
}

fn set(document: &mut Value, section: Section, values: &Value, owners: &BTreeMap<(&str, &str), &Value>) -> Result<()>
{
    let keys: &[&str] = if section.name == "artwork_layer" { &["record","remove_aperture_ids"] } else { &["record"] };
    check_values(values,keys)?;
    let original = &values["record"];
    let old = object(section.records(document),&original["id"]);
    protected(old,original)?;
    let row = validation::normalize_record(document,section,original)?;
    guard_owner(owners,section,&row["id"],"record")?;
    if section.name == "footprint" && old.is_some_and(|old|
        ["members","pins","placement","placement_envelope"].iter().any(|key| row[*key] != old[*key]))
    {
        return Err(Error::Conflict("배치와 멤버는 풋프린트 전용 작업으로 변경하십시오.").at_field("record"));
    }
    if section.name == "artwork_layer"
    {
        erase_apertures(document,&row["id"],&values["remove_aperture_ids"],row["use_state"] != "used",owners)?;
    }
    replace(document,section.parent,section.collection,row)
}

fn remove(document: &mut Value, section: Section, values: &Value, owners: &BTreeMap<(&str, &str), &Value>) -> Result<()>
{
    let keys: &[&str] = match section.name
    {
        "artwork_layer" => &["id","remove_aperture_ids"],
        "footprint" => &["id","remove_members"],
        _ => &["id"],
    };
    check_values(values,keys)?;
    let id = &values["id"];
    guard_owner(owners,section,id,"id")?;
    match section.name
    {
        "footprint" =>
        {
            let existing = object(section.records(document),id)
                .filter(|row| row["members"] == values["remove_members"])
                .ok_or_else(|| Error::Conflict("풋프린트와 함께 지울 정확한 멤버를 확인하십시오.").at_field("remove_members"))?;
            let members = rows(&existing["members"]).to_vec();
            for member in members
            {
                let collection = member["collection"].as_str().unwrap_or_default();
                let parent = member_parent(document,collection)?;
                erase(document,parent,collection,&member["id"])?;
            }
            for member in members_removed_geometry(&values["remove_members"])
            {
                super::super::design_edit::validate_removed_geometry(document,member)?;
            }
        }
        "artwork_layer" =>
        {
            erase_apertures(document,id,&values["remove_aperture_ids"],true,owners)?;
        }
        _ => (),
    }
    erase(document,section.parent,section.collection,id)
}

fn members_removed_geometry(members: &Value) -> impl Iterator<Item=&str>
{
    rows(members).iter().filter(|member| member["collection"] == "geometry").filter_map(|member| member["id"].as_str())
}

fn erase_apertures(document: &mut Value, artwork: &Value, confirmed: &Value, invalidate: bool, owners: &BTreeMap<(&str, &str), &Value>) -> Result<()>
{
    let expected = rows(&document["pcb"]["apertures"]).iter().filter(|row| invalidate && row["artwork_layer_id"] == *artwork)
        .map(|row| row["id"].clone()).collect::<Vec<_>>();
    if *confirmed != json!(expected)
    {
        return Err(Error::Conflict("함께 지울 정확한 제조 개구 목록을 확인하십시오.").at_field("remove_aperture_ids"));
    }
    for id in expected
    {
        if owners.contains_key(&("apertures",id.as_str().unwrap_or_default()))
        {
            return Err(Error::Conflict("풋프린트 소유 개구를 먼저 멤버에서 분리하십시오.").at_field("remove_aperture_ids"));
        }
        erase(document,"pcb","apertures",&id)?;
    }
    Ok(())
}

fn member_parent(document: &Value, collection: &str) -> Result<&'static str>
{
    validation::members(document,collection)?;
    Ok(if collection == "geometry" { "" } else { "pcb" })
}

fn collection_mut<'a>(document: &'a mut Value, parent: &str, collection: &str) -> Result<&'a mut Vec<Value>>
{
    if parent == "pcb" && document.get("pcb").is_none()
    {
        document["pcb"] = pcb_import::patch::empty_pcb();
    }
    if parent == "board" && document["board"].get("cutouts").is_none()
    {
        document["board"]["cutouts"] = json!([]);
    }
    let container = if parent.is_empty() { document } else { &mut document[parent] };
    container[collection].as_array_mut().ok_or_else(|| Error::Schema("PCB 원본 목록이 필요합니다.").at_field("record"))
}

fn replace(document: &mut Value, parent: &str, collection: &str, record: Value) -> Result<()>
{
    let rows = collection_mut(document,parent,collection)?;
    rows.retain(|row| row["id"] != record["id"]);
    rows.push(record);
    rows.sort_by(|first,second| first["id"].as_str().cmp(&second["id"].as_str()));
    Ok(())
}

fn erase(document: &mut Value, parent: &str, collection: &str, id: &Value) -> Result<()>
{
    let rows = collection_mut(document,parent,collection)?;
    let before = rows.len();
    rows.retain(|row| row["id"] != *id);
    if rows.len() == before
    {
        return Err(Error::Conflict("삭제할 PCB 원본이 없습니다.").at_field("id"));
    }
    Ok(())
}

fn edit_members(before: &Value, document: &mut Value, section: Section, values: &Value) -> Result<()>
{
    check_values(values,&["id","members","pins","placement_envelope","changes"])?;
    let id = &values["id"];
    identifier(id)?;
    let previous = object(section.records(before),id)
        .ok_or_else(|| Error::Conflict("실제 소유 풋프린트 원본을 선택하십시오.").at_field("changes"))?;
    let changes = values["changes"].as_array().filter(|rows|rows.len() <= 64)
        .ok_or_else(|| Error::Conflict("최대 64개의 멤버 변경을 명시하십시오.").at_field("changes"))?;
    let offered = rows(&previous["members"]).iter().chain(rows(&values["members"])).collect::<Vec<_>>();
    let ownership = owner_map(before);
    let mut seen = BTreeSet::new();
    let mut removed = Vec::new();
    let mut physical = false;
    for entry in changes
    {
        check_values(entry,&["collection","id","record"])?;
        let collection = entry["collection"].as_str().unwrap_or_default();
        let identity = identifier(&entry["id"])?;
        let owner = ownership.get(&(collection,entry["id"].as_str().unwrap_or_default()));
        if !seen.insert((collection,identity)) || owner.is_some_and(|owner| *owner != id)
            || !offered.iter().any(|member| member["id"] == entry["id"] && member["collection"] == collection)
        {
            return Err(Error::Conflict("소유한 멤버를 한 번씩 변경하십시오.").at_field("changes"));
        }
        let parent = member_parent(document,collection)?;
        let old = object(validation::members(before,collection)?,&entry["id"]);
        if entry["record"].is_null()
        {
            erase(document,parent,collection,&entry["id"])?;
            if collection == "geometry"
            {
                removed.push(identity);
            }
            physical = true;
            continue;
        }
        let mut record = entry["record"].clone();
        if record["id"] != entry["id"]
        {
            return Err(Error::Conflict("멤버 ID와 교체 원본이 다릅니다.").at_field("changes.record"));
        }
        if collection == "geometry"
        {
            super::super::design_edit::validate_pcb_member_geometry(document,&mut record,"changes.record")?;
        }
        else
        {
            let member = SECTIONS.into_iter().find(|section| section.collection == collection)
                .expect("허용한 PCB 멤버의 원본 분류를 찾았습니다.");
            protected(old,&record)?;
            record = validation::normalize_record(document,member,&record)?;
        }
        let old_physical = old.map(|row| super::super::footprint_metadata::physical_value(before,row)).transpose()?;
        physical |= old_physical.as_ref() != Some(&super::super::footprint_metadata::physical_value(document,&record)?);
        replace(document,parent,collection,record)?;
    }
    for id in removed
    {
        super::super::design_edit::validate_removed_geometry(document,&id.to_string())?;
    }
    let mut replacement = previous.clone();
    for key in ["members","pins","placement_envelope"]
    {
        replacement[key] = values[key].clone();
    }
    if !replacement["placement_envelope"].is_null()
    {
        validation::shape(document,&mut replacement["placement_envelope"],"footprint")?;
    }
    if previous["edit_state"] == "original" && (physical || replacement != *previous)
    {
        replacement["edit_state"] = json!("locally_modified");
    }
    replace(document,section.parent,section.collection,replacement)?;
    Ok(())
}
