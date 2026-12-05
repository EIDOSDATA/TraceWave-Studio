//! @brief 기존 구리면의 원래 경계, 급전과 섬의 ID를 일반 도체 편집과 함께 보존한다.

mod fill_geometry;

use super::{geometry, rows};
use crate::project::{canvas_scene, footprint_metadata::physical_value, parameter_edit::occupied};
use crate::{Error, Result, canonical_hash};
use geo::{Area, BooleanOps, Distance, Euclidean, Polygon};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

const KEY: &str = "rfad.copper-islands";
const FILL: &str = "copper_pour";
const RESTORE: &str = "restore_copper_outline";
const RECORDS: &str = "rfad.precision-origin";
const REPLAY: &str = "pcb.copper-pour.replay";
const FIELD: &str = "selection_ids";

#[derive(Default)]
pub(in crate::project) struct FillHistory
{
    pub(in crate::project) forward: Vec<Value>,
    pub(in crate::project) inverse: Vec<Value>,
    pub(in crate::project) changed: Vec<Uuid>,
}

/// @brief 초도 채움 이후 남아 있는 구리면 정의만 원래 영역 ID로 조회한다.
pub(in crate::project) fn active(document: &Value) -> impl Iterator<Item = (&str, &Value)>
{
    let records = rows(&document["extensions"][RECORDS]["records"]);
    records.iter().filter_map(|record| {
        if record["operation"] != "copper_pour" || records.iter().any(|later| {
            matches!(later["operation"].as_str(), Some("copper_pour" | "restore_copper_outline"))
                && later["engine"]["pour_parent"] == record["id"]
        })
        {
            return None;
        }
        Some((rows(&record["selection_ids"]).first()?.as_str()?, record))
    })
}

pub(in crate::project) fn on_layer(document: &Value, row: &Value, layer: &Value) -> bool
{
    let order = |identity: &Value| rows(&document["stackup"]).iter().find(|item| item["id"] == *identity)
        .and_then(|item| item["order"].as_u64());
    row["layer_id"] == *layer || (row["kind"] == "via" && order(&row["layer_id"])
        .zip(order(&row["end_layer_id"])).zip(order(layer)).is_some_and(|((first, last), query)| (first..=last).contains(&query)))
}

fn find<'a>(document: &'a Value, id: &str) -> Option<&'a Value>
{
    rows(&document["geometry"]).iter().find(|row| row["id"] == id)
}

fn required<'a>(document: &'a Value, id: &str) -> Result<&'a Value>
{
    find(document, id).ok_or(Error::Integrity("활성 구리면의 원래 도체를 찾을 수 없습니다."))
}

pub(super) fn registered_members<'a>(document: &'a Value, owner: &str) -> &'a [Value]
{
    rows(&document["extensions"][KEY]["owners"][owner])
}

fn snapshot(document: &Value, owner: &str) -> Result<Value>
{
    let members = registered_members(document, owner);
    let registered = !members.is_empty();
    let parts = if registered
    {
        members.iter().map(|id| required(document, id.as_str().unwrap_or_default()))
            .collect::<Result<Vec<_>>>()?
    }
    else
    {
        vec![required(document, owner)?]
    };
    if parts[0]["id"] != owner
    {
        return Err(Error::Integrity("구리면 소유권의 첫 도체 식별자가 원본과 다릅니다."));
    }
    Ok(json!({"registered":registered, "rows":parts}))
}

fn slots(owner: Uuid) -> Vec<Uuid>
{
    std::iter::once(owner).chain((1..16).map(|index| Uuid::new_v5(&owner, format!("copper-island:{index}").as_bytes())))
        .collect()
}

fn identity(value: &Value) -> Result<Uuid>
{
    Ok(serde_json::from_value(value.clone())?)
}

pub(in crate::project) fn command(operation: Value, patches: Vec<Value>) -> Value
{
    if patches.is_empty()
    {
        return operation;
    }
    json!({"type": REPLAY, "payload": {"command": operation, "islands": patches}})
}

pub(in crate::project) fn split(operation: &Value) -> (&Value, Option<&Value>)
{
    if operation["type"] == REPLAY
    {
        (&operation["payload"]["command"], Some(&operation["payload"]["islands"]))
    }
    else
    {
        (operation, None)
    }
}

#[derive(Clone, Copy)]
pub(in crate::project) enum Trigger<'a>
{
    Geometry(&'a [Uuid]),
    Pcb(&'a [Uuid]),
    Board,
    Stack,
    Parameters,
}

#[derive(Default)]
struct RefillScope
{
    boundary: bool,
    through_layers: bool,
    obstacles: bool,
    geometry: Vec<String>,
}

impl Trigger<'_>
{
    fn targets(self, before: &Value, after: &Value) -> Result<RefillScope>
    {
        let outline = |document: &Value| json!([document["board"]["outline"], document["board"]["frame_id"]]);
        let stack = |document: &Value| rows(&document["stackup"]).iter()
            .map(|row| json!([row["id"], row["role"], row["order"]])).collect::<Vec<_>>();
        let obstacles = |document: &Value| json!([document["board"]["cutouts"],document["pcb"]["holes"],document["pcb"]["keepouts"],document["ports"]]);
        let physical_changed = |extract: fn(&Value) -> Value| -> Result<bool> {
            Ok(physical_value(before, &extract(before))? != physical_value(after, &extract(after))?)
        };
        let change = |id: &str| -> Result<bool> {
            let old = find(before, id).unwrap_or(&Value::Null);
            let new = find(after, id).unwrap_or(&Value::Null);
            Ok(physical_value(before, old)? != physical_value(after, new)?)
        };
        let mut scope = RefillScope::default();
        match self
        {
            Self::Geometry(ids) | Self::Pcb(ids) =>
            {
                if matches!(self,Self::Pcb(_))
                {
                    scope.obstacles = physical_changed(obstacles)?;
                }
                for id in ids
                {
                    let id = id.to_string();
                    if change(&id)?
                    {
                        scope.geometry.push(id);
                    }
                }
            }
            Self::Board => { scope.boundary = physical_changed(outline)?; }
            Self::Stack => { scope.through_layers = stack(before) != stack(after); }
            Self::Parameters =>
            {
                scope.boundary = physical_changed(outline)?;
                scope.obstacles = physical_changed(obstacles)?;
                for row in rows(&before["geometry"])
                {
                    let id = row["id"].as_str().ok_or(Error::Integrity("재채움 전파에 원래 도체 UUID가 필요합니다."))?;
                    if change(id)?
                    {
                        scope.geometry.push(id.to_owned());
                    }
                }
            }
        }
        Ok(scope)
    }
}

/// @brief 변경 전후의 원문과 파생 도체를 같은 편집 명령의 정방향과 역방향에 봉인한다.
pub(in crate::project) fn propagate(before: &Value, after: &mut Value, trigger: Trigger<'_>) -> Result<FillHistory>
{
    let current = active(after).map(|(owner,record)| (owner.to_owned(),record["id"].clone())).collect::<BTreeMap<_,_>>();
    let mut zones = active(before).filter(|(owner,record)| current.get(*owner) == Some(&record["id"])).peekable();
    if zones.peek().is_none()
    {
        return Ok(FillHistory::default());
    }
    let scope = trigger.targets(before, after)?;
    let mut derived = FillHistory::default();
    for (owner, record) in zones
    {
        let source = required(after, owner)?;
        let affects = |document, shape: &Value| shape["net_id"] != source["net_id"] && on_layer(document, shape, &source["layer_id"]);
        let via_changed = scope.through_layers && rows(&after["geometry"]).iter().filter(|row| row["kind"] == "via")
            .any(|via| affects(before, via) != affects(after, via));
        let hit = scope.geometry.iter().any(|id| id == owner || find(before, id).is_some_and(|row| affects(before, row))
            || find(after, id).is_some_and(|row| affects(after, row)));
        if !scope.obstacles && !via_changed && !hit
        {
            if scope.boundary
            {
                let outline = original_outline(after, source, record)?;
                fill_geometry::original_outline(after, &outline)?;
            }
            continue;
        }
        let old = snapshot(before, owner)?;
        let current = snapshot(after, owner)?;
        let new = refill(after, owner, record, &current)?;
        if current == new
        {
            continue;
        }
        derived.forward.push(patch(owner, &old, &new)?);
        derived.inverse.push(patch(owner, &new, &old)?);
        derived.changed.extend(apply_snapshot(after, owner, &current, &new)?);
    }
    Ok(derived)
}

pub(crate) fn archive_source(operation: &Value) -> &Value
{
    split(operation).0
}

/// @brief ZIP의 구리면 전후 모습을 합쳐 원래 영수증의 섬 ID 순서를 복원한다.
pub(crate) fn archived_ids(operation: &Value, inverse: &Value) -> Result<Vec<Uuid>>
{
    let (_, forward) = split(operation);
    let (_, reversed) = split(inverse);
    let mut changed = Vec::new();
    for patch in forward.into_iter().flat_map(rows)
    {
        let previous = reversed.into_iter().flat_map(rows).find(|entry| entry["owner"] == patch["owner"])
            .ok_or(Error::Integrity("구리면 편집의 역방향 보존 이력이 없습니다."))?;
        let affected = rows(&patch["desired"]["rows"]).iter().chain(rows(&previous["desired"]["rows"]))
            .map(|row| identity(&row["id"])).collect::<Result<BTreeSet<_>>>()?;
        for id in affected
        {
            if !changed.contains(&id)
            {
                changed.push(id);
            }
        }
    }
    Ok(changed)
}

fn patch(owner: &str, before: &Value, after: &Value) -> Result<Value>
{
    Ok(json!({"owner":owner, "expected":canonical_hash(before)?, "desired":after}))
}

pub(in crate::project) fn replay(before: &Value, after: &mut Value, patches: &Value) -> Result<()>
{
    let patches = patches.as_array().filter(|patches| patches.len() <= 64)
        .ok_or(Error::Resource("구리면 편집 이력의 수를 확인하십시오.").at_field(KEY))?;
    let mut seen = BTreeSet::new();
    for patch in patches
    {
        let owner = patch["owner"].as_str().ok_or(Error::Integrity("구리면 이력의 소유 ID가 없습니다."))?;
        let old = snapshot(before, owner)?;
        if !seen.insert(owner) || patch["expected"] != canonical_hash(&old)? || !active(after).any(|(id, _)| id == owner)
        {
            return Err(Error::Conflict("구리면 재생성 이력이 현재 형상과 다릅니다.").at_field(KEY));
        }
        let current = snapshot(after, owner)?;
        apply_snapshot(after, owner, &current, &patch["desired"])?;
    }
    Ok(())
}

fn apply_snapshot(document: &mut Value, owner: &str, old: &Value, desired: &Value) -> Result<Vec<Uuid>>
{
    let previous = rows(&old["rows"]).iter().map(|row| identity(&row["id"])).collect::<Result<BTreeSet<_>>>()?;
    let mut parts = rows(&desired["rows"]).to_vec();
    let next = parts.iter().map(|row| identity(&row["id"])).collect::<Result<Vec<_>>>()?;
    let base = Uuid::parse_str(owner).map_err(|_| Error::Integrity("구리면 원본 UUID가 올바르지 않습니다."))?;
    let keep_registered = desired["registered"].as_bool().ok_or(Error::Integrity("구리면 이력의 소유권 표시가 없습니다."))?;
    let allowed = slots(base);
    if next.first() != Some(&base) || next.len() != next.iter().collect::<BTreeSet<_>>().len()
        || next.iter().any(|item| !allowed.contains(item)) || (!keep_registered && next.len() != 1)
    {
        return Err(Error::Conflict("다른 정의의 동박을 복원할 수 없습니다.").at_field(KEY));
    }
    let validate_base = parts[0].clone();
    for row in &mut parts
    {
        if row["kind"] != "planar_region" || ["frame_id", "layer_id", "net_id", "role", "material_ref", "include_in_em",
            "include_in_export"].iter().any(|name| row[*name] != validate_base[*name])
        {
            return Err(Error::Conflict("구리 섬의 넷, 층, 기준면 또는 속성이 채움 정의와 다릅니다.").at_field(KEY));
        }
        geometry::validate(document, row, KEY)?;
    }
    let list = document["geometry"].as_array_mut().ok_or(Error::Integrity("구리면의 설계 도체 목록이 없습니다."))?;
    let mut keep = Vec::with_capacity(list.len());
    for row in list.iter()
    {
        let id = identity(&row["id"])?;
        if previous.contains(&id)
        {
            continue;
        }
        if next.contains(&id)
        {
            return Err(Error::Conflict("복원할 구리 섬 ID가 다른 객체와 겹칩니다.").at_field(KEY));
        }
        keep.push(row.clone());
    }
    if keep.len() + parts.len() > 10_000
    {
        return Err(Error::Resource("구리면을 합친 설계 도체가 10000개를 초과했습니다.").at_field(KEY));
    }
    keep.append(&mut parts);
    keep.sort_by(|left, right| left["id"].as_str().cmp(&right["id"].as_str()));
    *list = keep;
    store_members(document,owner,keep_registered.then_some(next.as_slice()))?;
    Ok(previous.into_iter().chain(next).collect::<BTreeSet<_>>().into_iter().collect())
}

fn store_members(document: &mut Value, owner: &str, members: Option<&[Uuid]>) -> Result<()>
{
    let mut owners = document["extensions"][KEY]["owners"].as_object().cloned().unwrap_or_default();
    if let Some(members) = members
    {
        owners.insert(owner.to_owned(),json!(members));
    }
    else
    {
        owners.remove(owner);
    }
    if owners.is_empty()
    {
        document["extensions"].as_object_mut().ok_or(Error::Integrity("설계 확장 객체가 없습니다."))?.remove(KEY);
    }
    else
    {
        document["extensions"][KEY] = json!({"schema":"rfad.copper-islands/0.1", "owners":owners});
    }
    Ok(())
}

fn refill(document: &Value, owner: &str, record: &Value, current: &Value) -> Result<Value>
{
    let current_rows = rows(&current["rows"]);
    let original = original_outline(document, &current_rows[0], record)?;
    let obstacles = obstacles(document, &original)?;
    let parts = fill_geometry::fill(document, &original, &record["values"], obstacles)?;
    if parts.len() == 1 && parts[0] == fill_geometry::original_outline(document,&original)?
    {
        check_removed_members(document,current_rows,std::slice::from_ref(&original))?;
        let registered = current["registered"] == true || record["engine"]["island_scheme"] == 1;
        return Ok(json!({"registered":registered,"rows":[original]}));
    }
    let ids = assign(document, owner, current_rows, &parts)?;
    let mut output = Vec::new();
    let labels = canvas_scene::labels(rows(&document["geometry"]))?;
    let prefix = if original["role"] == "ground" { "접지면" } else { "면" };
    let start = format!("{prefix} ");
    let mut next_name = labels.values().filter_map(|name| name.strip_prefix(&start)?.parse::<u64>().ok()).max().unwrap_or(0);
    for (part, id) in parts.iter().zip(ids)
    {
        let mut row = fill_geometry::region_row(document, &original, part)?;
        row["id"] = json!(id);
        if let Some(old) = find(document, &id.to_string()).and_then(|row| row.get("name"))
        {
            row["name"] = old.clone();
        }
        else if row["id"] != owner
        {
            next_name = next_name.checked_add(1).ok_or(Error::Resource("파생 구리 섬 이름의 상한을 초과했습니다."))?;
            row["name"] = json!(format!("{prefix} {next_name:02}"));
        }
        output.push(row);
    }
    let order = slots(identity(&original["id"])?);
    output.sort_by_key(|row| identity(&row["id"]).ok().and_then(|id| order.iter().position(|slot| *slot == id)));
    check_removed_members(document,current_rows,&output)?;
    let registered = current["registered"] == true || output.len() > 1 || record["engine"]["island_scheme"] == 1;
    Ok(json!({"registered":registered,"rows":output}))
}

fn check_removed_members(document: &Value, current_rows: &[Value], output: &[Value]) -> Result<()>
{
    let kept = output.iter().map(|row| &row["id"]).collect::<Vec<_>>();
    if current_rows.iter().filter(|row| !kept.contains(&&row["id"])).any(|row| {
        rows(&document["connections"]).iter().any(|rule| rows(&rule["object_ids"]).contains(&row["id"]))
            || rows(&document["ports"]).iter().any(|port| ["positive_geometry_id", "reference_geometry_id"].iter().any(|field| port[*field] == row["id"]))
    })
    {
        return Err(Error::Conflict("급전 또는 기대 연결이 참조한 동박 섬이 사라집니다.").at_field(FIELD));
    }
    Ok(())
}


/// @brief 활성 섬의 원래 넷, 외곽과 간격을 편집 후보에 제공한다.
pub(in crate::project) fn review_values<'a>(document: &'a Value, row: &Value) -> Option<&'a Value>
{
    let identity = row["id"].as_str()?;
    let owner = owner_of(document,identity);
    active(document).find(|(id,_)| *id == owner).map(|(_,record)| &record["values"])
}

pub(in crate::project) fn owner_of<'a>(document: &'a Value, identity: &'a str) -> &'a str
{
    document["extensions"][KEY]["owners"].as_object().into_iter().flatten()
        .find(|(_,members)| rows(members).iter().any(|id| id == identity))
        .map_or(identity,|(owner,_)| owner.as_str())
}

pub(in crate::project) fn is_operation(operation: &str) -> bool
{
    matches!(operation,FILL | RESTORE)
}

pub(in crate::project) fn review_reason(document: &Value, selected: &[Value], operation: &str) -> &'static str
{
    if !matches!(selected,[row] if row["kind"] == "planar_region" && !row["net_id"].is_null())
    {
        return "넷이 지정된 다각형 구리 영역을 하나 선택하세요.";
    }
    if operation == RESTORE && review_values(document,&selected[0]).is_none()
    {
        return "활성 구리면 채움이 없습니다.";
    }
    ""
}

/// @brief 기존 재채움과 같은 네이티브 계산기로 정의를 만들거나 원래 외곽을 복원한다.
pub(in crate::project) fn edit_candidate(document: &Value, selected: &[Value], operation: &str, values: &Value)
    -> Result<(Vec<Value>,Vec<Value>,Value)>
{
    let reason = review_reason(document,selected,operation);
    if !reason.is_empty()
    {
        return Err(Error::Conflict(reason).at_field(FIELD));
    }
    let id = selected[0]["id"].as_str().ok_or(Error::Schema("구리면 ID가 필요합니다."))?;
    let owner = owner_of(document,id);
    let current = snapshot(document,owner)?;
    let old = rows(&current["rows"]);
    let source = &old[0];
    let previous = active(document).find(|(key,_)| *key == owner).map(|(_,record)| record);
    let outline = previous.map_or_else(|| json!({"outer":source["outer"],"holes":source["holes"]}),|record|record["engine"]["outline"].clone());
    let mut engine = json!({"name":"rfad.copper-pour","version":"0.2","outline":outline,"island_scheme":1,
        "pour_parent":previous.map(|entry| &entry["id"])});
    let record = json!({"engine":engine,"values":values});
    if operation == RESTORE
    {
        let original = original_outline(document,source,&record)?;
        let polygon = fill_geometry::original_outline(document,&original)?;
        if terminal_points(document,&source["id"])?.iter().any(|point| Euclidean.distance(point,&polygon) >= 1e-10)
        {
            return Err(Error::Conflict("원래 외곽에 기존 급전 단자를 유지할 수 없습니다.").at_field("ports"));
        }
        let output = vec![original];
        check_removed_members(document,old,&output)?;
        return Ok((old.to_vec(),output,engine));
    }
    if previous.is_some_and(|previous| previous["values"] == *values)
    {
        return Err(Error::Conflict("현재 구리면의 간격과 근사 허용값이 같습니다.").at_field("values"));
    }
    if std::iter::once(&outline["outer"]).chain(rows(&outline["holes"])).flat_map(rows).flat_map(rows)
        .any(|value| value.get("parameter_id").is_some())
    {
        return Err(Error::Conflict("원래 외곽의 좌표에 연결된 매개변수를 확인하십시오.").at_field(FIELD));
    }
    let output = refill(document,owner,&record,&current)?;
    engine["backend"] = json!({"name":"geo","version":"0.34.0","available":true,"reason":""});
    Ok((old.to_vec(),rows(&output["rows"]).to_vec(),engine))
}

/// @brief 명령의 정방향과 역방향에서 현재 활성 정의에 맞는 섬 목록을 복원한다.
pub(in crate::project) fn update_explicit_members(document: &mut Value, payload: &Value, reverse: &Value) -> Result<()>
{
    let new = &payload["replacement_origin"];
    let record = if new.is_null() {&reverse["replacement_origin"]} else {new};
    if !record["operation"].as_str().is_some_and(is_operation)
    {
        return Ok(());
    }
    let owner = record["selection_ids"][0].as_str().ok_or(Error::Integrity("구리면 정의의 원래 소유 ID가 없습니다."))?;
    let Some((_,active)) = active(document).find(|(key,_)| *key == owner)
    else
    {
        return store_members(document,owner,None);
    };
    let ids = rows(&payload["replacement_objects"]).iter().map(|row| identity(&row["id"])).collect::<Result<Vec<_>>>()?;
    let owner_id = Uuid::parse_str(owner).map_err(|_| Error::Integrity("구리면 정의의 UUID가 유효하지 않습니다."))?;
    let slots = slots(owner_id);
    if ids.first() != Some(&owner_id) || ids.iter().any(|id| !slots.contains(id))
    {
        return Err(Error::Integrity("구리면 정의와 실제 섬 슬롯이 다릅니다."));
    }
    let registered = ids.len() > 1 || active["engine"]["island_scheme"] == 1;
    store_members(document,owner,registered.then_some(ids.as_slice()))
}

fn original_outline(document: &Value, source: &Value, record: &Value) -> Result<Value>
{
    let mut original = source.clone();
    original["outer"] = record["engine"]["outline"]["outer"].clone();
    original["holes"] = record["engine"]["outline"]["holes"].clone();
    frame(document, &original)?;
    Ok(original)
}

fn frame(document: &Value, row: &Value) -> Result<()>
{
    if row["frame_id"] != document["board"]["frame_id"]
    {
        return Err(Error::Conflict("구리면과 장애물을 기판 좌표계에 배치하십시오.").at_field("frame_id"));
    }
    Ok(())
}

fn obstacles(document: &Value, source: &Value) -> Result<Vec<Polygon>>
{
    let zones = active(document).collect::<BTreeMap<_, _>>();
    let children: BTreeSet<&str> = zones.keys().flat_map(|owner| registered_members(document, owner).iter()
        .filter_map(Value::as_str).filter(move |id| id != owner)).collect();
    let layer = &source["layer_id"];
    let mut shapes = Vec::new();
    let mut remaining = 65_536usize;
    let mut include = |shape: Polygon| -> Result<()> {
        let points = shape.exterior().0.len() + shape.interiors().iter().map(|ring| ring.0.len()).sum::<usize>();
        remaining = remaining.checked_sub(points)
            .ok_or(Error::Resource("한 구리면 계산의 전체 장애물 꼭짓점 상한을 초과했습니다.").at_field(FIELD))?;
        shapes.push(shape);
        Ok(())
    };
    for row in rows(&document["geometry"]).iter().filter(|row| row["net_id"] != source["net_id"] && on_layer(document, row, layer))
    {
        let id = row["id"].as_str().unwrap_or_default();
        if children.contains(id)
        {
            continue;
        }
        frame(document, row)?;
        let geometry = if let Some(zone) = zones.get(id)
        {
            let mut original = row.clone();
            original["outer"] = zone["engine"]["outline"]["outer"].clone();
            original["holes"] = zone["engine"]["outline"]["holes"].clone();
            fill_geometry::conductor(document, &original)?
        }
        else
        {
            fill_geometry::conductor(document, row)?
        };
        include(geometry)?;
    }
    let keepouts = rows(&document["pcb"]["keepouts"]).iter().filter(|row| row["prohibit"]["copper_pours"] == true
        && (row["all_conductor_layers"] == true || rows(&row["layer_ids"]).contains(layer)));
    for row in keepouts.chain(rows(&document["board"]["cutouts"])).chain(rows(&document["pcb"]["holes"]))
    {
        frame(document, row)?;
        include(fill_geometry::mechanical(document, row)?)?;
    }
    Ok(shapes)
}

fn terminal_points(document: &Value, id: &Value) -> Result<Vec<geo::Point>>
{
    let mut found = Vec::new();
    for port in rows(&document["ports"])
    {
        for (field, endpoint) in [("positive_geometry_id", "stop"), ("reference_geometry_id", "start")]
        {
            if port[field] == *id
            {
                let point = &port["excitation_box"][endpoint];
                if point.is_null()
                {
                    return Err(Error::Conflict("구리면을 참조하는 급전 위치를 먼저 지정하세요.").at_field("ports"));
                }
                found.push(fill_geometry::point(document, point)?);
            }
        }
    }
    Ok(found)
}

/// @brief 기존 급전 위치, 원래 섬과 겹치는 면적, 예약된 UUID 순으로 결과 섬을 대응한다.
fn assign(document: &Value, owner: &str, old: &[Value], parts: &[Polygon]) -> Result<Vec<Uuid>>
{
    let base = identity(&old[0]["id"])?;
    let mut placed = vec![None; parts.len()];
    let mut used = BTreeSet::new();
    let mut pinned = BTreeSet::new();
    let mut overlap = Vec::new();
    for row in old
    {
        let key = identity(&row["id"])?;
        let locations = terminal_points(document, &row["id"])?;
        if !locations.is_empty()
        {
            let available: Vec<_> = parts.iter().enumerate().filter(|(_, part)| locations.iter()
                .all(|point| Euclidean.distance(point, *part) < 1e-10)).map(|(index, _)| index).collect();
            let [index] = available.as_slice() else
            {
                return Err(Error::Conflict("구리면 분할 또는 병합으로 기존 급전 단자를 유지할 수 없습니다.").at_field("ports"));
            };
            if placed[*index].replace(key).is_some()
            {
                return Err(Error::Conflict("한 구리 섬에 두 기존 급전 단자의 소유 ID를 유지할 수 없습니다.").at_field("ports"));
            }
            used.insert(key);
            pinned.insert(key);
        }
        let previous = fill_geometry::conductor(document, row)?;
        for (index, part) in parts.iter().enumerate()
        {
            let area = previous.intersection(part).unsigned_area();
            if area > 0.0
            {
                overlap.push((key, index, area));
            }
        }
    }
    overlap.sort_by(|(a, index_a, area_a), (b, index_b, area_b)| (a != &base).cmp(&(b != &base))
        .then(area_b.total_cmp(area_a)).then(a.cmp(b)).then(index_a.cmp(index_b)));
    for (id, index, _) in overlap
    {
        if placed[index].is_none() && used.insert(id)
        {
            placed[index] = Some(id);
        }
    }
    if !used.contains(&base)
    {
        let eligible = |index: usize, unused: bool| {
            let choice = placed[index];
            if unused { choice.is_none() } else { choice.is_some_and(|id| !pinned.contains(&id)) }
        };
        let larger = |first: &usize, second: &usize| parts[*first].unsigned_area().total_cmp(&parts[*second].unsigned_area())
            .then(second.cmp(first));
        let index = (0..parts.len()).filter(|&index| eligible(index, true)).max_by(larger)
            .or_else(|| (0..parts.len()).filter(|&index| eligible(index, false)).max_by(larger))
            .ok_or(Error::Conflict("급전에 연결된 구리 섬의 원본 ID를 유지할 수 없습니다.").at_field("ports"))?;
        if let Some(id) = placed[index].replace(base)
        {
            used.remove(&id);
        }
        used.insert(base);
    }
    let mut free = slots(base).into_iter().filter(|id| !used.contains(id));
    placed.into_iter().map(|id| {
        if let Some(id) = id
        {
            return Ok(id);
        }
        let id = free.next().ok_or(Error::Resource("구리 섬의 예약 UUID가 부족합니다.").at_field(FIELD))?;
        let key = id.to_string();
        if (occupied(document, &key) || document["parameters"].get(&key).is_some())
            && !registered_members(document, owner).contains(&json!(id))
        {
            return Err(Error::Conflict("구리 섬에 필요한 ID를 다른 도체가 사용합니다.").at_field(FIELD));
        }
        Ok(id)
    }).collect()
}

#[cfg(test)]
mod tests
{
    use super::*;

    fn millimetres(value: f64) -> Value
    {
        json!({"value_si": value * 0.001, "dimension": "length", "display_unit": "mm",
            "status": "user_entered", "source_refs": ["원래 사용자 좌표"]})
    }

    fn xy(x: f64, y: f64) -> Value
    {
        json!([millimetres(x), millimetres(y)])
    }

    /// @brief 한 도체 변경으로 구리면을 나누고 급전과 과거 경계를 같은 이력에서 복원한다.
    #[test]
    fn split_copper_keeps_terminal_and_exact_inverse()
    {
        let plane = Uuid::new_v4();
        let track = Uuid::new_v4();
        let frame = Uuid::new_v4();
        let layer = Uuid::new_v4();
        let common = json!({"role": "ground", "frame_id": frame, "layer_id": layer, "net_id": Uuid::new_v4(),
            "material_ref": null, "source_ref": null, "include_in_em": true, "include_in_export": true});
        let outline = json!({"outer": [xy(1.0,1.0),xy(11.0,1.0),xy(11.0,9.0),xy(1.0,9.0)], "holes": []});
        let mut copper = common.clone();
        copper["id"] = json!(plane);
        copper["kind"] = json!("planar_region");
        copper["name"] = json!("접지면 06");
        copper["outer"] = outline["outer"].clone();
        copper["holes"] = outline["holes"].clone();
        let mut obstacle = common;
        obstacle["id"] = json!(track);
        obstacle["kind"] = json!("line_path");
        obstacle["net_id"] = json!(Uuid::new_v4());
        obstacle["start"] = xy(6.0,0.1);
        obstacle["end"] = xy(6.0,0.3);
        obstacle["width"] = millimetres(0.4);
        let mut before = json!({"frames": {"board": {"id":frame}}, "board": {"frame_id":frame,
            "outline":{"kind":"rectangle", "width":millimetres(12.0), "height":millimetres(10.0)}},
            "stackup":[{"id":layer, "order":0, "role":"conductor"}], "geometry":[copper,obstacle],
            "nets":[{"id":copper["net_id"]},{"id":obstacle["net_id"]}],
            "ports":[{"reference_geometry_id":plane,"excitation_box":{"start":[millimetres(2.0),millimetres(2.0),millimetres(0.0)]}}],
            "extensions":{(RECORDS):{"records":[{"id":Uuid::new_v4(), "operation":"copper_pour", "selection_ids":[plane],
                "engine":{"outline":outline, "island_scheme":1}, "values":{"clearance_mm":0.25, "tolerance_mm":0.01}}]},
                (KEY):{"schema":"rfad.copper-islands/0.1", "owners":{(plane.to_string()):[plane]}}}});
        before["geometry"].as_array_mut().unwrap().sort_by(|left,right| left["id"].as_str().cmp(&right["id"].as_str()));
        let mut edited = before.clone();
        let row = edited["geometry"].as_array_mut().unwrap().iter_mut().find(|row| row["id"] == json!(track)).unwrap();
        row["end"] = xy(6.0,9.8);
        let mut after = edited.clone();
        let history = propagate(&before, &mut after, Trigger::Geometry(&[track])).unwrap();
        let owner = plane.to_string();
        assert_eq!(registered_members(&after, &owner), &[json!(plane), json!(slots(plane)[1])]);
        let point = geo::Point::new(2.0, 2.0);
        let primary = fill_geometry::conductor(&after, required(&after, &owner).unwrap()).unwrap();
        assert_eq!(Euclidean.distance(&point, &primary), 0.0);
        let mut restored = after.clone();
        let track_saved = restored["geometry"].as_array_mut().unwrap().iter_mut().find(|row| row["id"] == json!(track)).unwrap();
        *track_saved = required(&before, &track.to_string()).unwrap().clone();
        replay(&after, &mut restored, &json!(history.inverse)).unwrap();
        assert_eq!(restored, before);
        replay(&before, &mut edited, &json!(history.forward)).unwrap();
        assert_eq!(edited, after);
    }
}
