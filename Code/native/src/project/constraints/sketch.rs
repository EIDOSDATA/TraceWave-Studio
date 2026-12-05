//! @brief 공개 스케치 구속의 조회, 후보 검토, 원자 적용과 보존 명령을 제공한다.

mod analysis;
mod solve;

use super::{SKETCH,TOLERANCE,find,relation_residual,rows,sketch_model::{Model,Shape,distance}};
use crate::project::{Edit,EditTarget,NativeCommand,PendingEdit,Project,ReceiptRecord,RETENTION_SECONDS,
    check_cached_request,external_key};
use crate::{Error,Result,canonical_bytes,canonical_hash};
use serde_json::{Value,json};
use std::collections::{BTreeMap,BTreeSet};
use uuid::Uuid;

pub(crate) const PROFILE: &str = "rfad.sketch-constraints/0.1";
pub(crate) const GET: &str = "precision.sketch.get";
pub(crate) const PREVIEW: &str = "precision.sketch.preview";
pub(crate) const APPLY: &str = "precision.sketch.apply";
pub(crate) const COMMAND: &str = "sketch.constraints.replace";
pub(crate) const READS: &[&str] = &[GET,PREVIEW];

pub(in crate::project) fn capabilities() -> Value
{
    json!({"get":GET,"preview":PREVIEW,"apply":APPLY,"operation":"solve","shapes":["line_path","arc_path","pad"],"plane":"board"})
}

type Names = BTreeMap<String,String>;

#[derive(Clone,Copy)]
struct Field
{
    key: &'static str,
    source: &'static str,
    component: Option<usize>,
    label: &'static str,
    angular: bool,
}

const LINE: &[Field] = &[
    Field {key:"sx",source:"start",component:Some(0),label:"시작점 X",angular:false},
    Field {key:"sy",source:"start",component:Some(1),label:"시작점 Y",angular:false},
    Field {key:"ex",source:"end",component:Some(0),label:"끝점 X",angular:false},
    Field {key:"ey",source:"end",component:Some(1),label:"끝점 Y",angular:false},
];
const ARC: &[Field] = &[
    Field {key:"cx",source:"center",component:Some(0),label:"중심 X",angular:false},
    Field {key:"cy",source:"center",component:Some(1),label:"중심 Y",angular:false},
    Field {key:"radius",source:"radius",component:None,label:"원호 반경",angular:false},
    Field {key:"start",source:"start_angle",component:None,label:"원호 시작각",angular:true},
    Field {key:"sweep",source:"sweep_angle",component:None,label:"원호 회전량",angular:true},
];
const PAD: &[Field] = &[
    Field {key:"cx",source:"center",component:Some(0),label:"중심 X",angular:false},
    Field {key:"cy",source:"center",component:Some(1),label:"중심 Y",angular:false},
    Field {key:"rotation",source:"rotation",component:None,label:"패드 회전각",angular:true},
];

fn fields_of(shape: Shape) -> &'static [Field]
{
    match shape
    {
        Shape::Line {..} => LINE,
        Shape::Arc {..} => ARC,
        Shape::Pad {rotation:None,..} => &PAD[..2],
        Shape::Pad {..} => PAD,
    }
}

impl Field
{
    fn raw<'a>(self, row: &'a Value) -> &'a Value
    {
        let raw = &row[self.source];
        self.component.map_or(raw, |index| &raw[index])
    }

    fn angular_name(key: &Value) -> bool
    {
        matches!(key.as_str(),Some("start" | "sweep" | "rotation"))
    }
}

fn anchors(row: &Value) -> &'static [&'static str]
{
    match row["kind"].as_str()
    {
        Some("line_path") => &["start","end"],
        Some("arc_path") => &["start","end","center"],
        Some("pad") => &["center"],
        _ => &[],
    }
}

fn anchor(id: &Value, point: &str) -> Value
{
    json!({"id":id,"point":point})
}

fn proper_point(model: &Model<'_>, id: &Value) -> Result<Value>
{
    let point = match model.shape(id)?
    {
        Shape::Line {..} => "start",
        _ => "center",
    };
    Ok(anchor(id,point))
}

fn point_name(value: &str) -> &'static str
{
    match value
    {
        "start" => "시작점",
        "end" => "끝점",
        _ => "중심",
    }
}

fn groups(document: &Value) -> &[Value]
{
    rows(&document["extensions"][SKETCH]["groups"])
}

fn geometry_names(document: &Value) -> Result<Names>
{
    crate::project::native_geometry_labels(rows(&document["geometry"]))
}

fn name_for<'a>(names: &'a Names, id: &'a Value) -> &'a str
{
    let id = id.as_str().unwrap_or_default();
    names.get(id).map_or(id,String::as_str)
}

fn displayed_value(row: &Value) -> Option<(f64,&'static str)>
{
    let value = row["value"].as_f64()?;
    if row["kind"] == "angle" || Field::angular_name(&row["field"])
    {
        Some((value.to_degrees(),"deg"))
    }
    else
    {
        Some((value,"mm"))
    }
}

/// @brief RC10에 표시한 유효 숫자 아홉 자리와 단위를 유지한다.
fn significant(value: f64) -> String
{
    if value == 0.0
    {
        return "0".to_owned();
    }
    let scientific = format!("{value:.8e}");
    let Some((mantissa,power)) = scientific.split_once('e')
    else
    {
        return scientific;
    };
    let exponent = power.parse::<i32>().unwrap_or_default();
    if !(-4..9).contains(&exponent)
    {
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        return format!("{mantissa}e{exponent:+03}");
    }
    let decimals = (8-exponent).max(0) as usize;
    let fixed = format!("{value:.decimals$}");
    if decimals == 0
    {
        fixed
    }
    else
    {
        fixed.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// @brief 원래 이름과 기준점 및 구동값을 붙인 공개 관계 이름을 만든다.
fn label(document: &Value, names: &Names, row: &Value) -> String
{
    let kind = row["kind"].as_str().unwrap_or_default();
    let caption = match kind
    {
        "fixed" => "기준점 고정",
        "offset" => "기준점과의 거리",
        "scalar" => LINE.iter().chain(ARC).chain(PAD).find(|field| row["field"] == field.key)
            .map_or("치수 고정",|field| field.label),
        "length" => "선 길이",
        "angle" => "기준축과의 각도",
        "parallel" => "기준축과 평행",
        "perpendicular" => "기준축과 수직",
        "coincident" => "점 일치",
        "point_on_line" => "선 위의 점",
        "midpoint" => "선분 중점",
        "tangent" => "접선",
        "contact" => "급전 접촉",
        "equal_length" => "두 선의 동일 길이",
        "equal_radius" => "두 원호의 동일 반경",
        "concentric" => "두 원호의 동심",
        "lines_parallel" => "두 선의 평행",
        "lines_perpendicular" => "두 선의 직교",
        "mirror_points" => "기준축 대칭점",
        _ => kind,
    };
    let refs = rows(&row["refs"]);
    let names = refs.iter().map(|point| name_for(names,&point["id"])).collect::<Vec<_>>();
    if names.is_empty()
    {
        return caption.to_owned();
    }
    if kind == "contact"
    {
        let port = find(document,"ports",&row["port_id"]).and_then(|port| port["name"].as_str()).unwrap_or_default();
        let terminal = match row["end"].as_str()
        {
            Some("start") => "기준단",
            _ => "신호단",
        };
        return format!("{caption} / {port} {terminal} / {}",names[0]);
    }
    let mut caption = caption.to_owned();
    if let Some((value,unit)) = displayed_value(row)
    {
        let value = if row["value"].as_f64().unwrap_or_default().abs() < TOLERANCE
        {
            0.0
        }
        else
        {
            value
        };
        caption.push_str(&format!(" {} {unit}",significant(value)));
    }
    if let Some(axis) = row["axis"].as_str()
    {
        caption.push_str(&format!(" / {}",axis.to_uppercase()));
    }
    let point = |index: usize| point_name(refs[index]["point"].as_str().unwrap_or_default());
    let title = match kind
    {
        "length" | "angle" | "parallel" | "perpendicular" => names[0].to_owned(),
        "equal_length" | "equal_radius" | "concentric" | "lines_parallel" | "lines_perpendicular" => names.join(" / "),
        "point_on_line" | "midpoint" => format!("{} {} 및 {} 선분",names[0],point(0),names[1]),
        _ => names.iter().enumerate().map(|(index,name)| format!("{name} {}",point(index))).collect::<Vec<_>>().join(" / "),
    };
    format!("{caption} / {title}")
}

fn dimensions(document: &Value, names: &Names, group: &Value) -> Vec<Value>
{
    rows(&group["constraints"]).iter().enumerate().filter_map(|(index,row)| {
        displayed_value(row).map(|(value,unit)| json!({"index":index,"label":label(document,names,row),"unit":unit,"value":value}))
    }).collect()
}

fn residual(model: &Model<'_>, row: &Value) -> Result<[f64;2]>
{
    relation_residual(model,row,row["kind"].as_str().unwrap_or_default(),rows(&row["refs"]))
}

fn relation(kind: &str, refs: &[Value], values: Value) -> Value
{
    let mut row = json!({"kind":kind,"refs":refs});
    if let (Some(output),Some(values)) = (row.as_object_mut(),values.as_object())
    {
        output.extend(values.iter().map(|(key,value)| (key.clone(),value.clone())));
    }
    row
}

pub(super) fn exact_fields(value: &Value, allowed: &[&str]) -> bool
{
    value.as_object().is_some_and(|fields| fields.len() == allowed.len()
        && allowed.iter().all(|key| fields.contains_key(*key)))
}

pub(super) fn uuid(value: &Value, field: &'static str) -> Result<Uuid>
{
    let text = super::identity(value,field)?;
    Uuid::parse_str(text).map_err(|_| Error::Schema("정규 UUID 문자열이 필요합니다.").at_field(field))
}

pub(super) fn hash<'a>(value: &'a Value, field: &'static str) -> Result<&'a str>
{
    value.as_str().filter(|text| crate::archive::valid_digest(text))
        .ok_or(Error::Schema("검토한 제안의 SHA-256을 확인하세요.").at_field(field))
}

fn validate_input(method: &str, input: &Value) -> Result<Uuid>
{
    let mut keys = vec!["expected_revision"];
    if method == APPLY
    {
        keys.extend(["command_id","review_hash"]);
    }
    let operation = input["operation"].as_str().unwrap_or_default();
    if method != GET
    {
        keys.push("operation");
        match operation
        {
            "complete" => keys.extend(["name","selection_ids","datum","axis","requested"]),
            "remove" => keys.push("id"),
            "solve" => keys.extend(["id","edits"]),
            _ => return Err(Error::Schema("스케치 구속 작업을 선택하세요.").at_field("operation")),
        }
    }
    if !exact_fields(input,&keys)
    {
        return Err(Error::Schema("공개 스케치 요청의 필드가 다릅니다."));
    }
    let revision = uuid(&input["expected_revision"],"expected_revision")?;
    if method == APPLY
    {
        uuid(&input["command_id"],"command_id")?;
        hash(&input["review_hash"],"review_hash")?;
    }
    if operation == "complete"
    {
        let name = input["name"].as_str().filter(|name| (1..=256).contains(&name.chars().count())
            && *name == name.trim() && !name.chars().any(char::is_control));
        if name.is_none()
        {
            return Err(Error::Schema("이름은 앞뒤 공백과 제어 문자가 없는 1~256자여야 합니다.").at_field("name"));
        }
        let ids = input["selection_ids"].as_array().filter(|ids| (1..=12).contains(&ids.len()))
            .ok_or(Error::Resource("스케치에는 선·원호·패드 1~12개를 선택하세요.").at_field("selection_ids"))?;
        let unique = ids.iter().map(|id| uuid(id,"selection_ids")).collect::<Result<BTreeSet<_>>>()?;
        if ids.len() != unique.len()
        {
            return Err(Error::Conflict("스케치 객체를 중복 선택했습니다.").at_field("selection_ids"));
        }
        let datum = &input["datum"];
        if !exact_fields(datum,&["id","point"]) || !matches!(datum["point"].as_str(),Some("start" | "end" | "center"))
        {
            return Err(Error::Schema("스케치 기준점을 확인하세요.").at_field("datum"));
        }
        uuid(&datum["id"],"datum")?;
        if !ids.contains(&datum["id"]) || !matches!(input["axis"].as_str(),Some("x" | "y"))
        {
            return Err(Error::Conflict("선택한 객체의 기준점과 X 또는 Y 기준축을 지정하세요.").at_field("datum"));
        }
        if !input["requested"].is_null()
        {
            let requested = input["requested"].as_array().filter(|rows| rows.len() <= 80)
                .ok_or(Error::Schema("제안 선택 목록을 확인하세요.").at_field("requested"))?;
            let unique = requested.iter().map(|value| hash(value,"requested")).collect::<Result<BTreeSet<_>>>()?;
            if unique.len() != requested.len()
            {
                return Err(Error::Conflict("같은 제안을 한 번만 선택하세요.").at_field("requested"));
            }
        }
    }
    if matches!(operation,"remove" | "solve")
    {
        uuid(&input["id"],"id")?;
    }
    if operation == "solve"
    {
        let edits = input["edits"].as_array().filter(|edits| (1..=512).contains(&edits.len()))
            .ok_or(Error::Schema("변경할 구동 치수를 선택하세요.").at_field("edits"))?;
        let mut seen = BTreeSet::new();
        for edit in edits
        {
            if !exact_fields(edit,&["index","value"]) || edit["index"].as_u64().is_none_or(|index| !seen.insert(index))
                || edit["value"].as_f64().is_none_or(|value| !value.is_finite())
            {
                return Err(Error::Schema("구동 치수 행 번호와 중복 선택을 확인하세요.").at_field("edits"));
            }
        }
    }
    Ok(revision)
}

fn get(document: &Value) -> Result<Value>
{
    let model = Model::new(document);
    let names = geometry_names(document)?;
    let mut shapes = Vec::new();
    for row in rows(&document["geometry"])
    {
        let points = anchors(row).iter().map(|name| {
            let reference = anchor(&row["id"],name);
            let position = model.location(&reference)?;
            Ok(json!({"ref":reference,"name":point_name(name),"point_mm":position}))
        }).collect::<Result<Vec<_>>>();
        if let Ok(points) = points && !points.is_empty()
        {
            shapes.push(json!({"id":row["id"],"name":name_for(&names,&row["id"]),"points":points}));
        }
    }
    let groups = groups(document).iter().map(|row| {
        let mut view = row.clone();
        for (source,destination) in [("constraints","labels"),("protected","preserved")]
        {
            view[destination] = json!(rows(&row[source]).iter().map(|item| label(document,&names,item)).collect::<Vec<_>>());
        }
        view["dimensions"] = json!(dimensions(document,&names,row));
        view
    }).collect::<Vec<_>>();
    Ok(json!({"profile":PROFILE,"project_id":document["project_id"],"revision_id":document["revision_id"],"shapes":shapes,"groups":groups}))
}

fn preview(document: &Value, input: &Value) -> Result<(Value,Option<Value>)>
{
    let names = geometry_names(document)?;
    let mut summary = json!({"variables":null,"before":null,"after":null,"proposals":[],"existing":[],"conflicts":[]});
    let proposal = (|| -> Result<Value> {
        let original = groups(document).iter().find(|row| row["id"] == input["id"]);
        let payload = match input["operation"].as_str()
        {
            Some("complete") =>
            {
                let setup = json!({"name":input["name"],"selection_ids":input["selection_ids"],"datum":input["datum"],"axis":input["axis"]});
                let proposal = analysis::analyze(document,&names,&setup,input["requested"].as_array().map(Vec::as_slice),None)?;
                summary = proposal.summary;
                if !rows(&summary["conflicts"]).is_empty()
                {
                    return Err(Error::Conflict("선택한 제안과 보존 관계의 충돌을 해결하세요."));
                }
                if proposal.plan.is_empty()
                {
                    return Err(Error::Conflict("추가할 독립 제안이 없습니다."));
                }
                let id = Uuid::new_v5(&uuid(&document["project_id"],"project_id")?,
                    format!("sketch:{}",canonical_hash(&json!({"setup":setup,"constraints":proposal.plan}))?).as_bytes());
                let id = json!(id);
                let mut group = setup;
                group["id"] = id.clone();
                group["constraints"] = json!(proposal.plan);
                group["protected"] = json!(proposal.observed);
                json!({"id":id,"expected":groups(document).iter().find(|row| row["id"] == id),"replacement":group})
            }
            Some("remove") =>
            {
                let group = original.ok_or(Error::Conflict("삭제할 구속을 찾을 수 없습니다."))?;
                summary = analysis::analyze(document,&names,group,Some(&[]),None)?.summary;
                summary["after"] = analysis::analyze(document,&names,group,Some(&[]),Some(&group["id"]))?.summary["before"].clone();
                summary["proposals"] = json!([]);
                summary["conflicts"] = json!([]);
                json!({"id":group["id"],"expected":group,"replacement":null})
            }
            Some("solve") =>
            {
                let group = original.ok_or(Error::Conflict("편집할 구속을 찾을 수 없습니다."))?;
                let result = solve::solve(document,&names,group,rows(&input["edits"]))?;
                summary = result.summary;
                if !rows(&summary["conflicts"]).is_empty()
                {
                    return Err(Error::Conflict("함께 만족할 수 없는 치수나 보존 관계를 확인하세요."));
                }
                json!({"id":group["id"],"expected":group,"replacement":result.group,"geometry":result.geometry})
            }
            _ => return Err(Error::Schema("스케치 구속 작업을 선택하세요.")),
        };
        change(document,&payload)?;
        Ok(payload)
    })();
    match proposal
    {
        Ok(payload) =>
        {
            let digest = canonical_hash(&json!({"base":canonical_hash(document)?,"command":payload}))?;
            summary["can_apply"] = json!(true);
            summary["review_hash"] = json!(digest);
            summary["message"] = json!("");
            Ok((summary,Some(payload)))
        }
        Err(error) =>
        {
            let message = error.to_string();
            summary["can_apply"] = json!(false);
            summary["review_hash"] = Value::Null;
            summary["message"] = json!(message.split_once(' ').map_or(message.as_str(),|(_,message)| message));
            Ok((summary,None))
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

/// @brief 검토한 그룹과 연결 좌표만 교체하고 정확한 역명령을 보존한다.
fn change(before: &Value, payload: &Value) -> Result<Change>
{
    let id = uuid(&payload["id"],"id")?;
    let original = groups(before).iter().find(|group| group["id"] == payload["id"]);
    let replacement = &payload["replacement"];
    let old = original.unwrap_or(&Value::Null);
    if *old != payload["expected"] || old.is_null() && replacement.is_null()
    {
        return Err(Error::Conflict("검토한 스케치 구속과 현재 원본이 다릅니다.").at_field("id"));
    }
    if !replacement.is_null() && replacement["id"] != payload["id"]
    {
        return Err(Error::Integrity("스케치 구속 ID가 원본과 다릅니다.").at_field("id"));
    }
    let mut document = before.clone();
    document["schema_version"] = json!("rfad.project/0.6");
    let mut inverse = json!({"id":id,"expected":replacement,"replacement":old});
    let mut changed = vec![id];
    if let Some(geometry) = payload.get("geometry")
    {
        let geometry = geometry.as_array().filter(|rows| rows.len() <= 12 && !old.is_null() && !replacement.is_null())
            .ok_or(Error::Schema("연립 구속으로 편집할 저장 형상을 확인하세요.").at_field("geometry"))?;
        let mut backwards = Vec::new();
        let shapes = document["geometry"].as_array_mut().ok_or(Error::Integrity("프로젝트 형상 목록이 없습니다."))?;
        for edit in geometry
        {
            let base = &edit["before"];
            let next = &edit["after"];
            let target = uuid(&base["id"],"geometry")?;
            if !exact_fields(edit,&["before","after"]) || changed.contains(&target) || next["id"] != base["id"]
                || next["kind"] != base["kind"] || !rows(&old["selection_ids"]).contains(&base["id"])
                || !rows(&replacement["selection_ids"]).contains(&base["id"])
            {
                return Err(Error::Conflict("검토한 구속 형상과 현재 개정이 다릅니다.").at_field("geometry"));
            }
            let mut checked = next.clone();
            crate::project::design_edit::validate_pcb_member_geometry(before,&mut checked,"geometry")?;
            let stored = shapes.iter_mut().find(|row| **row == *base)
                .ok_or(Error::Conflict("검토한 구속 형상과 현재 개정이 다릅니다.").at_field("geometry"))?;
            backwards.push(json!({"before":checked,"after":base}));
            *stored = checked;
            changed.push(target);
        }
        inverse["geometry"] = json!(backwards);
    }
    let mut remaining = groups(before).iter().filter(|group| group["id"] != payload["id"]).cloned().collect::<Vec<_>>();
    if !replacement.is_null()
    {
        remaining.push(replacement.clone());
    }
    remaining.sort_by(|left,right| left["id"].as_str().cmp(&right["id"].as_str()));
    if remaining.is_empty()
    {
        if let Some(extensions) = document["extensions"].as_object_mut()
        {
            extensions.remove(SKETCH);
        }
    }
    else
    {
        document["extensions"][SKETCH] = json!({"schema":PROFILE,"groups":remaining});
    }
    super::validate(&document)?;
    Ok(Change {document,inverse:operation(&inverse),changed})
}

pub(crate) fn replay(before: &Value, payload: &Value) -> Result<Value>
{
    let fields: &[&str] = if payload.get("geometry").is_some()
    {
        &["id","expected","replacement","geometry"]
    }
    else
    {
        &["id","expected","replacement"]
    };
    if !exact_fields(payload,fields)
    {
        return Err(Error::Schema("보존 스케치 명령의 필드가 다릅니다."));
    }
    Ok(change(before,payload)?.document)
}

pub(crate) fn archive_ids(payload: &Value) -> Result<Vec<Uuid>>
{
    let mut changed = vec![uuid(&payload["id"],"id")?];
    changed.extend(rows(&payload["geometry"]).iter().map(|edit| uuid(&edit["before"]["id"],"geometry")).collect::<Result<Vec<_>>>()?);
    Ok(changed)
}

impl Project
{
    pub(crate) fn public_sketch_read(&self, method: &str, input: &Value) -> Result<Value>
    {
        let expected = validate_input(method,input)?;
        let document = self.sketch_revision(expected)?;
        let view = if method == GET
        {
            get(&document)?
        }
        else
        {
            preview(&document,input)?.0
        };
        if canonical_bytes(&view)?.len() > 256*1024
        {
            return Err(Error::Resource("스케치 표시 자료가 전송 범위를 초과했습니다.").at_field("selection_ids"));
        }
        Ok(view)
    }

    pub(crate) fn public_sketch_apply(&mut self, epoch: Uuid, key: &str, digest: String, input: &Value, now: i64) -> Result<Value>
    {
        let expected = validate_input(APPLY,input)?;
        let command_id = uuid(&input["command_id"],"command_id")?;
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
        let before = self.sketch_revision(expected)?;
        let (view,payload) = preview(&before,input)?;
        let payload = payload.ok_or(Error::Conflict("검토한 스케치 구속의 차단 원인을 해결하세요.").at_field("requested"))?;
        if view["review_hash"] != input["review_hash"]
        {
            return Err(Error::Conflict("미리보기한 구속과 적용할 후보가 다릅니다.").at_field("review_hash"));
        }
        let change = change(&before,&payload)?;
        let revision_id = Uuid::new_v4();
        let mut flags = vec!["revision","sketch_constraints"];
        if change.changed.len() > 1
        {
            flags.extend(["geometry","physics","network","metrics","assessment","exports"]);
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
        response(self.state.receipts.get(&key).ok_or(Error::Integrity("스케치 구속 적용 영수증이 없습니다."))?)
    }

    fn sketch_revision(&self, expected: Uuid) -> Result<Value>
    {
        if expected != self.head()
        {
            return Err(Error::Conflict("스케치 구속의 기준 개정이 바뀌었습니다.").at_field("expected_revision"));
        }
        self.read_revision(expected)
    }
}

fn response(record: &ReceiptRecord) -> Result<Value>
{
    let (Some(NativeCommand::Design {forward,schema_migration,..}),Some(public)) = (&record.native_command,&record.public)
    else
    {
        return Err(Error::Conflict("스케치 구속에 사용한 원래 영수증이 아닙니다."));
    };
    if forward["type"] != COMMAND
    {
        return Err(Error::Conflict("스케치 구속에 사용한 원래 영수증이 아닙니다."));
    }
    let receipt = &record.receipt;
    let mut result = json!({"project_id":receipt.project_id,"new_revision":receipt.new_revision,"revision_hash":receipt.revision_hash,
        "changed_ids":receipt.changed_ids,"invalidation_set":receipt.invalidation_set,"history":public.history,
        "sketch_id":forward["payload"]["id"]});
    if let Some(migration) = schema_migration
    {
        result["schema_migration"] = migration.clone();
    }
    Ok(result)
}
