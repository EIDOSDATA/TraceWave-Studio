//! @brief 홀·급전 스마트 치수의 공개 조회와 구동 편집을 개정에 보존한다.

mod geometry;

use super::{SMART,TOLERANCE,find,number,point,rows};
use super::sketch::{exact_fields,hash,uuid};
use crate::project::{Edit,EditTarget,NativeCommand,PendingEdit,Project,ReceiptRecord,RETENTION_SECONDS,
    canvas_public,check_cached_request,external_key,pcb_import::patch};
use crate::{Error,Result,canonical_bytes,canonical_hash};
use serde_json::{Value,json};
use std::collections::BTreeSet;
use uuid::Uuid;

pub(crate) const PROFILE: &str = "rfad.smart-dimensions/0.1";
pub(crate) const GET: &str = "precision.smart.get";
pub(crate) const PREVIEW: &str = "precision.smart.preview";
pub(crate) const APPLY: &str = "precision.smart.apply";
pub(crate) const COMMAND: &str = "dimension.smart.replace";
pub(crate) const READS: &[&str] = &[GET,PREVIEW];
const REASON: &str = "스마트 치수 구동 거리 변경";

fn items(document: &Value) -> &[Value]
{
    rows(&document["extensions"][SMART]["items"])
}

fn holes(document: &Value) -> impl Iterator<Item=&Value>
{
    rows(&document["pcb"]["holes"]).iter().chain(rows(&document["geometry"]).iter().filter(|row| row["kind"] == "via"))
}

fn hole_center(document: &Value, row: &Value) -> Result<[f64;3]>
{
    if document["board"].is_null() || row["frame_id"] != document["board"]["frame_id"]
    {
        return Err(Error::Conflict("같은 기판 좌표계에 있는 홀 중심을 선택하세요.").at_field("anchors"));
    }
    let shape = row.get("shape").unwrap_or(row);
    let center = shape.get("center").ok_or(Error::Conflict("명시 중심이 없는 홀입니다.").at_field("anchors"))?;
    let [x,y] = point(document,center)?;
    Ok([x,y,0.0])
}

pub(super) fn positions(document: &Value, kind: &str, ids: &[Value]) -> Result<[[f64;3];2]>
{
    match (kind,ids)
    {
        ("holes",[first,second]) =>
        {
            let lookup = |id: &Value|
            {
                let row = holes(document).find(|row| row["id"] == *id)
                    .ok_or(Error::Conflict("기록한 홀이 현재 개정에 없습니다.").at_field("anchors"))?;
                hole_center(document,row)
            };
            Ok([lookup(first)?,lookup(second)?])
        }
        ("feed",[id]) =>
        {
            let port = find(document,"ports",id).filter(|port| port.get("excitation_box").is_some())
                .ok_or(Error::Conflict("급전 양단의 실제 좌표를 먼저 지정하세요.").at_field("anchors"))?;
            let endpoint = |key: &str| -> Result<[f64;3]>
            {
                let raw = &port["excitation_box"][key];
                let [x,y] = point(document,raw)?;
                Ok([x,y,number(document,&raw[2],"length")?])
            };
            Ok([endpoint("start")?,endpoint("stop")?])
        }
        _ => Err(Error::Schema("두 홀 또는 하나의 급전 양단을 선택하세요.").at_field("anchors")),
    }
}

fn points(document: &Value, anchors: &Value) -> Result<[[f64;3];2]>
{
    positions(document,anchors["kind"].as_str().unwrap_or_default(),rows(&anchors["ids"]))
}

fn difference([first,second]: [[f64;3];2]) -> [f64;3]
{
    std::array::from_fn(|index| second[index]-first[index])
}

fn measurement(points: [[f64;3];2]) -> Value
{
    let [x,y,z] = difference(points);
    let planar = x.hypot(y);
    let distance = planar.hypot(z);
    json!({"points_mm":points,"delta_mm":[x,y,z],"distance_mm":distance,
        "azimuth_deg":(planar > TOLERANCE).then(|| y.atan2(x).to_degrees()),
        "elevation_deg":(distance > TOLERANCE).then(|| z.atan2(planar).to_degrees())})
}

fn error_text(error: &Error) -> (String,String)
{
    let text = error.to_string();
    if let Some((code,message)) = text.split_once(' ')
    {
        return (code.to_owned(),message.to_owned());
    }
    ("E_CONFLICT".to_owned(),text)
}

fn measure(document: &Value, anchors: &Value) -> Value
{
    match points(document,anchors)
    {
        Ok(points) => json!({"measurement":measurement(points),"reason":"",
            "drive_reason":geometry::drive_reason(document,anchors,points)}),
        Err(error) =>
        {
            let (_,reason) = error_text(&error);
            json!({"measurement":null,"reason":reason,"drive_reason":reason})
        }
    }
}

fn get(document: &Value) -> Result<Value>
{
    let names = crate::project::native_geometry_labels(rows(&document["geometry"]))?;
    let holes = holes(document).filter_map(|row| {
        let point = hole_center(document,row).ok()?;
        let name = row["name"].as_str().or_else(|| names.get(row["id"].as_str().unwrap_or_default()).map(String::as_str));
        Some(json!({"id":row["id"],"name":name,"point_mm":point}))
    }).collect::<Vec<_>>();
    let map_name = |id: &Value| names.get(id.as_str().unwrap_or_default()).map_or("미정",String::as_str);
    let ports = rows(&document["ports"]).iter().map(|row| {
        let mut view = measure(document,&json!({"kind":"feed","ids":[row["id"]]}));
        view["id"] = row["id"].clone();
        view["name"] = row["name"].clone();
        view["reference_name"] = json!(map_name(&row["reference_geometry_id"]));
        view["positive_name"] = json!(map_name(&row["positive_geometry_id"]));
        view
    }).collect::<Vec<_>>();
    let items = items(document).iter().map(|row| {
        let mut view = row.clone();
        let measured = measure(document,&row["anchors"]);
        for key in ["measurement","reason","drive_reason"]
        {
            view[key] = measured[key].clone();
        }
        view
    }).collect::<Vec<_>>();
    Ok(json!({"profile":PROFILE,"project_id":document["project_id"],"revision_id":document["revision_id"],
        "holes":holes,"ports":ports,"items":items}))
}

fn validate_anchors(anchors: &Value) -> Result<()>
{
    if !exact_fields(anchors,&["kind","ids"]) || !matches!((anchors["kind"].as_str(),anchors["ids"].as_array().map(Vec::len)),
        (Some("holes"),Some(2)) | (Some("feed"),Some(1)))
    {
        return Err(Error::Schema("두 홀 또는 하나의 급전 양단을 선택하세요.").at_field("anchors"));
    }
    let ids = rows(&anchors["ids"]);
    let unique = ids.iter().map(|value| uuid(value,"anchors.ids")).collect::<Result<BTreeSet<_>>>()?;
    if unique.len() != ids.len()
    {
        return Err(Error::Conflict("서로 다른 두 홀을 선택하세요.").at_field("anchors"));
    }
    Ok(())
}

fn validate_record(record: &Value, fresh: bool) -> Result<()>
{
    if !exact_fields(record,&["id","name","anchors","mode","target_mm"])
    {
        return Err(Error::Schema("스마트 치수의 필드를 확인하세요.").at_field("record"));
    }
    if !fresh || !record["id"].is_null()
    {
        uuid(&record["id"],"id")?;
    }
    if record["name"].as_str().is_none_or(|name| !(1..=256).contains(&name.chars().count())
        || name != name.trim() || name.chars().any(char::is_control))
    {
        return Err(Error::Schema("이름은 앞뒤 공백과 제어 문자가 없는 1~256자여야 합니다.").at_field("name"));
    }
    validate_anchors(&record["anchors"])?;
    match record["mode"].as_str()
    {
        Some("reference") if record["target_mm"].is_null() => Ok(()),
        Some("driving") =>
        {
            if record["target_mm"].as_f64().is_none_or(|value| !(value > TOLERANCE && value <= 1e6))
            {
                return Err(Error::Unit("양수 구동 거리를 mm로 입력하세요.").at_field("target_mm"));
            }
            Ok(())
        }
        _ => Err(Error::Schema("참조 치수와 구동 치수 모드를 확인하세요.").at_field("mode")),
    }
}

fn input(method: &str, data: &Value) -> Result<Uuid>
{
    let mut keys = vec!["expected_revision"];
    if method == APPLY
    {
        keys.extend(["command_id","review_hash"]);
    }
    if method != GET
    {
        keys.push("operation");
        match data["operation"].as_str()
        {
            Some("save") => keys.push("record"),
            Some("remove") => keys.push("id"),
            _ => return Err(Error::Schema("지원하는 치수 편집 작업을 선택하세요.").at_field("operation")),
        }
    }
    if !exact_fields(data,&keys)
    {
        return Err(Error::Schema("공개 스마트 치수의 요청 필드가 다릅니다."));
    }
    let revision = uuid(&data["expected_revision"],"expected_revision")?;
    if method == APPLY
    {
        uuid(&data["command_id"],"command_id")?;
        hash(&data["review_hash"],"review_hash")?;
    }
    if data["operation"] == "save"
    {
        validate_record(&data["record"],true)?;
    }
    if data["operation"] == "remove"
    {
        uuid(&data["id"],"id")?;
    }
    Ok(revision)
}

fn same_anchors(left: &Value, right: &Value) -> bool
{
    left["kind"] == right["kind"] && rows(&left["ids"]).iter().all(|id| rows(&right["ids"]).contains(id))
}

fn review(document: &Value, data: &Value) -> Result<(Value,Option<Value>)>
{
    let result = (|| -> Result<(Value,Value)> {
        let existing = items(document);
        let mut replacement = data["record"].clone();
        let mut pcb_patch = Value::Null;
        let mut measured = Value::Null;
        let id = if data["operation"] == "remove"
        {
            let id = &data["id"];
            if existing.iter().all(|record| record["id"] != *id)
            {
                return Err(Error::Conflict("삭제할 치수를 찾을 수 없습니다.").at_field("id"));
            }
            id.clone()
        }
        else
        {
            let anchors = replacement["anchors"].clone();
            let id = if replacement["id"].is_null()
            {
                if existing.iter().any(|row| same_anchors(&anchors,&row["anchors"]))
                {
                    return Err(Error::Conflict("이미 저장한 쌍입니다. 저장 치수 목록에서 편집하세요.").at_field("anchors"));
                }
                json!(Uuid::new_v5(&uuid(&document["project_id"],"project_id")?,
                    format!("smart:{}",canonical_hash(&anchors)?).as_bytes()))
            }
            else
            {
                if existing.iter().all(|row| row["id"] != replacement["id"] || row["anchors"] != anchors)
                {
                    return Err(Error::Conflict("기존 치수는 저장한 기준 쌍을 사용합니다.").at_field("anchors"));
                }
                replacement["id"].clone()
            };
            let original = existing.iter().find(|row| row["id"] == id);
            replacement["id"] = id.clone();
            if original == Some(&replacement)
            {
                return Err(Error::Conflict("저장한 치수와 같은 입력입니다.").at_field("record"));
            }
            let candidate = if replacement["mode"] == "driving"
            {
                let target = replacement["target_mm"].as_f64().unwrap_or_default();
                let candidate = geometry::drive(document,&anchors,target)?;
                if candidate != *document
                {
                    pcb_patch = patch::build(document,&candidate,"smart_dimension.drive",REASON)?.payload;
                }
                candidate
            }
            else
            {
                document.clone()
            };
            match points(&candidate,&anchors)
            {
                Ok(points) => measured = measurement(points),
                Err(error) if original.is_none() || replacement["mode"] != "reference" => return Err(error),
                Err(_) => {}
            }
            id
        };
        let expected = existing.iter().find(|row| row["id"] == id);
        let payload = json!({"id":id,"expected":expected,"replacement":replacement,"pcb_patch":pcb_patch});
        let change = change(document,&payload)?;
        let scene = if pcb_patch.is_null()
        {
            Value::Null
        }
        else
        {
            canvas_public::public_scene(&change.document)?
        };
        let digest = canonical_hash(&json!({"base":canonical_hash(document)?,"command":payload}))?;
        Ok((json!({"can_apply":true,"review_hash":digest,"message":"","measurement":measured,"scene":scene,
            "changes":change.changed[1..]}),payload))
    })();
    match result
    {
        Ok((view,payload)) => Ok((view,Some(payload))),
        Err(error) =>
        {
            let (code,message) = error_text(&error);
            Ok((json!({"can_apply":false,"review_hash":null,"message":message,"diagnostic":code,
                "measurement":null,"scene":null,"changes":[]}),None))
        }
    }
}

struct Change
{
    document: Value,
    inverse: Value,
    changed: Vec<Uuid>,
}

fn operation(payload: &Value) -> Value
{
    json!({"type":COMMAND,"payload":payload})
}

fn change(before: &Value, payload: &Value) -> Result<Change>
{
    let id = uuid(&payload["id"],"id")?;
    let old = items(before).iter().find(|record| record["id"] == payload["id"]).unwrap_or(&Value::Null);
    let next = &payload["replacement"];
    if *old != payload["expected"] || old.is_null() && next.is_null()
    {
        return Err(Error::Conflict("수정할 치수가 검토 이후 바뀌었습니다.").at_field("id"));
    }
    if !next.is_null()
    {
        if next["id"] != payload["id"]
        {
            return Err(Error::Integrity("치수의 안정 ID가 다릅니다.").at_field("id"));
        }
        validate_record(next,false)?;
    }
    let pcb = &payload["pcb_patch"];
    let (mut document,inverse_patch) = if pcb.is_null()
    {
        (before.clone(),Value::Null)
    }
    else
    {
        let after = patch::apply(before,pcb)?;
        let reason = pcb["reason"].as_str().ok_or(Error::Integrity("PCB 변경의 원래 사유가 없습니다."))?;
        let inverse = patch::build(&after,before,"history.restore",reason)?.payload;
        (after,inverse)
    };
    let mut remaining = items(before).iter().filter(|record| record["id"] != payload["id"]).cloned().collect::<Vec<_>>();
    if !next.is_null()
    {
        remaining.push(next.clone());
    }
    remaining.sort_by(|left,right| left["id"].as_str().cmp(&right["id"].as_str()));
    document["schema_version"] = json!("rfad.project/0.6");
    if remaining.is_empty()
    {
        if let Some(extensions) = document["extensions"].as_object_mut()
        {
            extensions.remove(SMART);
        }
    }
    else
    {
        document["extensions"][SMART] = json!({"schema":PROFILE,"items":remaining});
    }
    if pcb.is_null()
    {
        super::validate(&document)?;
    }
    else
    {
        crate::project::pcb_features::validate_document(&document)?;
    }
    let inverse = operation(&json!({"id":id,"expected":next,"replacement":old,"pcb_patch":inverse_patch}));
    Ok(Change {document,inverse,changed:archive_ids(payload)?})
}

pub(crate) fn replay(before: &Value, payload: &Value) -> Result<Value>
{
    if !exact_fields(payload,&["id","expected","replacement","pcb_patch"])
    {
        return Err(Error::Schema("보존 스마트 치수 명령의 필드가 다릅니다."));
    }
    Ok(change(before,payload)?.document)
}

pub(crate) fn archive_ids(payload: &Value) -> Result<Vec<Uuid>>
{
    let mut changed = vec![uuid(&payload["id"],"id")?];
    for record in rows(&payload["pcb_patch"]["changes"])
    {
        let id = uuid(&record["id"],"pcb_patch.changes.id")?;
        if !changed.contains(&id)
        {
            changed.push(id);
        }
    }
    Ok(changed)
}

impl Project
{
    pub(crate) fn public_smart_read(&self, method: &str, data: &Value) -> Result<Value>
    {
        let document = self.smart_revision(input(method,data)?)?;
        let view = if method == GET
        {
            get(&document)?
        }
        else
        {
            review(&document,data)?.0
        };
        if canonical_bytes(&view)?.len() > 512*1024
        {
            return Err(Error::Resource("스마트 치수의 표시 자료가 전송 범위를 초과했습니다.").at_field("scene"));
        }
        Ok(view)
    }

    pub(crate) fn public_smart_apply(&mut self, epoch: Uuid, key: &str, digest: String, data: &Value, now: i64) -> Result<Value>
    {
        let expected = input(APPLY,data)?;
        let command_id = uuid(&data["command_id"],"command_id")?;
        let key = external_key(epoch,key)?;
        self.reject_other_response_key(key,&digest,now)?;
        if let Some(record) = self.state.receipts.get(&key)
        {
            let public = record.public.as_ref().ok_or(Error::Conflict("이미 사용한 요청 키입니다."))?;
            check_cached_request(public.expires_at,&record.request_hash,&digest,now)?;
            return response(record);
        }
        if self.state.jobs.contains_key(&key)
        {
            return Err(Error::Conflict("같은 키가 다른 작업을 가리킵니다."));
        }
        self.check_epoch(epoch,now)?;
        self.replay_or_check(key,command_id,expected,&digest)?;
        let before = self.smart_revision(expected)?;
        let (view,payload) = review(&before,data)?;
        let payload = payload.ok_or(Error::Conflict("스마트 치수의 차단 원인을 해결하세요.").at_field("record"))?;
        if view["review_hash"] != data["review_hash"]
        {
            return Err(Error::Conflict("미리보기와 적용할 치수/형상이 다릅니다. 다시 검토하세요.").at_field("review_hash"));
        }
        let change = change(&before,&payload)?;
        let revision_id = Uuid::new_v4();
        let mut flags = vec!["revision","smart_dimensions"];
        if change.changed.len() > 1
        {
            flags.extend(["geometry","physics","network","metrics","assessment","exports","design_checks"]);
        }
        let flags = flags.into_iter().map(str::to_owned).collect::<Vec<_>>();
        let mut history = self.edit_history().clone();
        history.record(Edit {before:expected,after:revision_id,command_id:Some(command_id),target:EditTarget::Archive {
            changed_ids:change.changed.clone(),undo_changed_ids:None,undo_invalidation:flags.clone(),redo_invalidation:flags.clone()
        }});
        let migration = (before["schema_version"] != change.document["schema_version"]).then(||
            json!({"from":before["schema_version"],"to":change.document["schema_version"],"original_revision":expected}));
        self.commit_edit(change.document,PendingEdit {request_key:key,request_hash:digest,command_id,revision_id,
            changed_ids:change.changed,invalidation_set:Some(flags),history_action:None,public_expires_at:Some(now+RETENTION_SECONDS),
            native_command:Some(NativeCommand::Design {forward:operation(&payload),inverse:change.inverse,
                schema_migration:migration,design_rules_editor:None})
        },history)?;
        response(self.state.receipts.get(&key).ok_or(Error::Integrity("스마트 치수 적용 영수증이 없습니다."))?)
    }

    fn smart_revision(&self, expected: Uuid) -> Result<Value>
    {
        if expected != self.head()
        {
            return Err(Error::Conflict("스마트 치수의 기준 개정이 바뀌었습니다.").at_field("expected_revision"));
        }
        self.read_revision(expected)
    }
}

fn response(record: &ReceiptRecord) -> Result<Value>
{
    let (Some(NativeCommand::Design {forward,schema_migration,..}),Some(public)) = (&record.native_command,&record.public)
    else
    {
        return Err(Error::Conflict("스마트 치수에 사용한 원래 영수증이 아닙니다."));
    };
    if forward["type"] != COMMAND
    {
        return Err(Error::Conflict("스마트 치수에 사용한 원래 영수증이 아닙니다."));
    }
    let receipt = &record.receipt;
    let mut result = json!({"project_id":receipt.project_id,"new_revision":receipt.new_revision,"revision_hash":receipt.revision_hash,
        "changed_ids":receipt.changed_ids,"invalidation_set":receipt.invalidation_set,"history":public.history,
        "dimension_id":forward["payload"]["id"]});
    if let Some(migration) = schema_migration
    {
        result["schema_migration"] = migration.clone();
    }
    Ok(result)
}
