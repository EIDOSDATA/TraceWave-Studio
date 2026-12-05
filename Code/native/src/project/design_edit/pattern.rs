//! @brief 연결된 선형·원형 반복의 보존 사본을 원본 편집에 맞춰 갱신한다.

use super::{geometry, geometry_dependencies, rows, stack};
use crate::project::design_validation::scalar;
use crate::{Error, Result, canonical_hash};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;
use uuid::Uuid;

const KEY: &str = "rfad.precision-origin";
const FIELD: &str = "selection_ids";

struct Feature<'a>
{
    root: &'a Value,
    head: &'a Value,
    seeds: BTreeSet<&'a str>,
    copies: BTreeSet<&'a str>,
}

fn features(document: &Value) -> Result<Vec<Feature<'_>>>
{
    let records = rows(&document["extensions"][KEY]["records"]);
    if records.len() > 128
    {
        return Err(Error::Resource("연결 반복의 보존 기록 상한을 초과했습니다.").at_field(FIELD));
    }
    let mut successors = BTreeMap::new();
    for record in records
    {
        if matches!(record["operation"].as_str(), Some("edit_linear_pattern" | "edit_circular_pattern" | "detach_pattern"))
            && let Some(parent) = record["engine"]["pattern_parent"].as_str()
            && successors.insert(parent, record).is_some()
        {
            return Err(Error::Conflict("반복 편집 이력에서 이전 설정을 하나로 정할 수 없습니다.").at_field(FIELD));
        }
    }
    let mut result = Vec::new();
    for root in records.iter().filter(|row| matches!(row["operation"].as_str(), Some("linear_pattern" | "circular_pattern")))
    {
        let mut current = root;
        let mut seen = BTreeSet::new();
        while let Some(next) = successors.get(identifier(&current["id"])?)
        {
            if !seen.insert(identifier(&current["id"])?)
            {
                return Err(Error::Conflict("반복 편집 이력에 순환 참조가 있습니다.").at_field(FIELD));
            }
            current = next;
        }
        if current["operation"] == "detach_pattern"
        {
            continue;
        }
        let seeds = rows(&root["selection_ids"]).iter().map(identifier).collect::<Result<BTreeSet<_>>>()?;
        let members = rows(&current["after"]).iter().map(|row| identifier(&row["id"])).collect::<Result<BTreeSet<_>>>()?;
        if seeds.is_empty() || members.len() > 16 || !seeds.is_subset(&members)
        {
            return Err(Error::Integrity("연결 반복 원본과 보존 사본 목록이 다릅니다.").at_field(FIELD));
        }
        let copies = members.difference(&seeds).copied().collect();
        result.push(Feature {root, head:current, seeds, copies});
    }
    Ok(result)
}

fn identifier(raw: &Value) -> Result<&str>
{
    raw.as_str().filter(|raw| Uuid::parse_str(raw).is_ok_and(|id| id.to_string() == *raw))
        .ok_or(Error::Schema("연결 반복에는 정규 UUID가 필요합니다.").at_field(FIELD))
}

pub(super) fn includes(document: &Value, id: &str) -> Result<bool>
{
    Ok(features(document)?.iter().any(|feature| feature.head["engine"]["linked_pattern"] == true && feature.seeds.contains(id)))
}

/// @brief 반복의 의존 순서로 사본을 평가하며 공통 ID와 원래 출처를 원자적으로 유지한다.
pub(in crate::project) fn propagate(before: &Value, after: &mut Value) -> Result<Vec<Uuid>>
{
    let previous = features(before)?;
    if previous.is_empty()
    {
        return Ok(Vec::new());
    }
    let active = features(after)?.into_iter().filter(|feature| feature.head["engine"]["linked_pattern"] == true)
        .map(|feature| Ok((identifier(&feature.root["id"])?.to_owned(),identifier(&feature.head["id"])?.to_owned())))
        .collect::<Result<BTreeMap<_,_>>>()?;
    let mut pending = previous.into_iter().filter(|feature|
        feature.root["id"].as_str().and_then(|root| active.get(root)).is_some_and(|head| feature.head["id"] == head.as_str()))
        .collect::<Vec<_>>();
    if pending.is_empty()
    {
        return Ok(Vec::new());
    }
    let index = |doc: &Value| -> Result<BTreeMap<String, Value>> {
        rows(&doc["geometry"]).iter().map(|row| Ok((identifier(&row["id"])?.to_owned(), row.clone()))).collect()
    };
    let old = index(before)?;
    let mut geometry = index(after)?;
    let mut changed = Vec::new();
    while !pending.is_empty()
    {
        let ready = pending.iter().enumerate().map(|(candidate, feature)| pending.iter().enumerate()
            .all(|(index, prior)| index == candidate || feature.seeds.is_disjoint(&prior.copies))).collect::<Vec<_>>();
        if !ready.contains(&true)
        {
            return Err(Error::Conflict("반복 원본 사이에 순환 의존성이 있습니다.").at_field(FIELD));
        }
        let mut remaining = Vec::new();
        for (feature, ready) in pending.into_iter().zip(ready)
        {
            if ready
            {
                apply_feature(after, &feature, &old, &mut geometry, &mut changed)?;
            }
            else
            {
                remaining.push(feature);
            }
        }
        pending = remaining;
    }
    if !changed.is_empty()
    {
        after["geometry"] = json!(geometry.into_values().collect::<Vec<_>>());
        for id in &changed
        {
            let key = id.to_string();
            let mut row = rows(&after["geometry"]).iter().find(|row| row["id"] == key).cloned()
                .ok_or(Error::Integrity("갱신한 반복 사본을 찾을 수 없습니다."))?;
            geometry::validate(after, &mut row, FIELD)?;
            geometry_dependencies::check(after, &key, old.get(&key), Some(&row))?;
        }
        stack::validate_layers(after)?;
    }
    Ok(changed)
}

fn apply_feature(document: &Value, feature: &Feature<'_>, old: &BTreeMap<String, Value>,
    geometry: &mut BTreeMap<String, Value>, changed: &mut Vec<Uuid>) -> Result<()>
{
    for id in feature.seeds.iter().chain(&feature.copies)
    {
        if !old.contains_key(*id) || !geometry.contains_key(*id)
        {
            return Err(Error::Conflict("반복의 일부를 삭제하려면 먼저 반복 연결을 해제하세요.").at_field(FIELD));
        }
    }
    if feature.copies.iter().any(|id| !same_except_name(&old[*id], &geometry[*id]))
    {
        return Err(Error::Conflict("연결된 사본의 형상은 반복 원본 또는 반복 설정에서 편집하세요.").at_field(FIELD));
    }
    if feature.seeds.iter().any(|id| old[*id] != geometry[*id])
    {
        for (id, row) in regenerate(document, feature, geometry)?
        {
            let key = id.to_string();
            if geometry[&key] != row
            {
                protected(document, feature, &key)?;
                geometry.insert(key, row);
                if !changed.contains(&id)
                {
                    changed.push(id);
                }
            }
        }
    }
    Ok(())
}

fn same_except_name(before: &Value, after: &Value) -> bool
{
    before.as_object().zip(after.as_object()).is_some_and(|(first, second)| {
        let is_field = |(key, _): &(&String, &Value)| key.as_str() != "name";
        first.iter().filter(is_field).eq(second.iter().filter(is_field))
    })
}

fn protected(document: &Value, feature: &Feature<'_>, id: &str) -> Result<()>
{
    if rows(&document["ports"]).iter().any(|port| port["positive_geometry_id"] == id || port["reference_geometry_id"] == id)
    {
        return Err(Error::Conflict("변경할 반복 사본에 급전 단자가 연결되어 있습니다.").at_field("ports"));
    }
    if rows(&document["connections"]).iter().any(|rule| rows(&rule["object_ids"]).iter().any(|object| object == id))
    {
        return Err(Error::Conflict("변경할 반복 사본에 기대 연결이 있습니다.").at_field("connections"));
    }
    if rows(&document["geometry"]).iter().any(|shape| shape["id"].as_str().is_some_and(|key|
        !feature.seeds.contains(key) && !feature.copies.contains(key)) && rows(&shape["pad_ids"]).iter().any(|pad| pad == id))
    {
        return Err(Error::Conflict("다른 비아가 사용하는 반복 패드를 변경할 수 없습니다.").at_field("geometry"));
    }
    Ok(())
}

fn regenerate(document: &Value, feature: &Feature<'_>, current: &BTreeMap<String, Value>) -> Result<Vec<(Uuid, Value)>>
{
    let source = rows(&feature.root["selection_ids"]).iter().map(|id| {
        current.get(identifier(id)?).ok_or(Error::Integrity("반복 원본을 찾지 못했습니다."))
    }).collect::<Result<Vec<_>>>()?;
    let root = Uuid::parse_str(identifier(&feature.root["id"])?).map_err(|_| Error::Integrity("반복 원본 UUID가 다릅니다."))?;
    let names = feature.copies.iter().map(|id| ((*id).to_owned(),current[*id]["name"].clone())).collect();
    let (_,copies) = generate(document,&source,&feature.root["operation"],&feature.head["values"],root,&names)?;
    if copies.len() != feature.copies.len() || copies.iter().any(|(id,_)| !feature.copies.contains(id.to_string().as_str()))
    {
        return Err(Error::Integrity("반복의 예약 사본 UUID가 보존 이력과 다릅니다.").at_field(FIELD));
    }
    Ok(copies)
}

type Copies = (Vec<Value>,Vec<(Uuid,Value)>);

/// @brief 같은 원본과 순번에 동일 사본 UUID를 사용해 생성과 자동 갱신을 함께 처리한다.
fn generate(document: &Value, source: &[&Value], operation: &Value, values: &Value, root: Uuid, names: &BTreeMap<String,Value>) -> Result<Copies>
{
    let count = values["count"].as_f64().filter(|count| !source.is_empty() && count.fract() == 0.0 && *count >= 2.0
        && *count <= (16 / source.len()) as f64)
        .ok_or_else(|| Error::Resource("반복 수는 원본을 포함한 정수이며 전체 16개 이하여야 합니다.").at_field("count"))? as usize;
    let excluded = excluded(values,count)?;
    let included = (0..count).filter(|index| !excluded.contains(&(index+1))).collect::<Vec<_>>();
    spacing(operation,values,&included)?;
    let ids = source.iter().map(|row| identifier(&row["id"])).collect::<Result<Vec<_>>>()?;
    let mut seen = source.iter().zip(&ids).map(|(row,&id)| Ok((id,BTreeSet::from([canonical_hash(row)?]))))
        .collect::<Result<BTreeMap<_,_>>>()?;
    let labels = crate::project::canvas_scene::labels(rows(&document["geometry"]))?;
    let mut used_names = labels.into_values().chain(names.values().filter_map(|name|name.as_str().map(str::to_owned))).collect::<BTreeSet<_>>();
    let mut copied = Vec::new();
    for index in included.into_iter().skip(1)
    {
        let step = Transform::parse(operation,values,index)?;
        let assigned = |id: &str| Uuid::new_v5(&root,format!("pattern:{index}:{id}").as_bytes());
        for (input,&id) in source.iter().zip(&ids)
        {
            let mut row = (*input).clone();
            step.apply(document,&mut row)?;
            if !seen.get_mut(id).expect("검증한 반복 원본").insert(canonical_hash(&row)?)
            {
                return Err(Error::Conflict("반복해도 기존과 같은 위치와 형상이 있습니다.").at_field(FIELD));
            }
            let id = assigned(id);
            row["id"] = json!(id);
            if row.get("pad_ids").is_some()
            {
                row["pad_ids"] = json!(rows(&row["pad_ids"]).iter().map(|pad| {
                    let pad = identifier(pad)?;
                    if !ids.contains(&pad)
                    {
                        return Err(Error::Conflict("비아와 연결 패드를 함께 반복으로 선택하세요.").at_field(FIELD));
                    }
                    Ok(assigned(pad))
                }).collect::<Result<Vec<_>>>()?);
            }
            if let Some(name) = names.get(&id.to_string())
            {
                if name.is_null()
                {
                    row.as_object_mut().expect("반복 사본의 형상 원본").remove("name");
                }
                else
                {
                    row["name"] = name.clone();
                }
            }
            else
            {
                let prefix = crate::project::canvas_scene::shape_name_prefix(&row);
                let name = crate::project::canvas_scene::numbered_name(prefix,used_names.iter().map(String::as_str));
                used_names.insert(name.clone());
                row["name"] = json!(name);
            }
            copied.push((id,row));
        }
    }
    Ok((source.iter().map(|row| (*row).clone()).collect(),copied))
}

fn excluded(values: &Value, count: usize) -> Result<BTreeSet<usize>>
{
    let Some(raw) = values.get("excluded_instances")
    else
    {
        return Ok(BTreeSet::new());
    };
    let values = raw.as_array().filter(|indices| indices.len() < count)
        .ok_or_else(|| Error::Schema("제외 순번에는 원본을 제외한 2~반복 수 사이의 정수를 한 번씩 지정하세요.").at_field("excluded_instances"))?;
    let mut omitted = BTreeSet::new();
    for index in values
    {
        let index = index.as_u64().map(|index| index as usize).filter(|index| (2..=count).contains(index))
            .ok_or_else(|| Error::Schema("제외 순번은 원본을 제외한 정수여야 합니다.").at_field("excluded_instances"))?;
        if !omitted.insert(index)
        {
            return Err(Error::Schema("제외 순번을 한 번씩 지정하십시오.").at_field("excluded_instances"));
        }
    }
    Ok(omitted)
}

fn spacing(operation: &Value, values: &Value, included: &[usize]) -> Result<()>
{
    let finite = |field: &'static str| values[field].as_f64().filter(|number| number.is_finite())
        .ok_or_else(|| Error::Unit("반복에 유한한 수량이 필요합니다.").at_field(field));
    if operation == "linear_pattern"
    {
        let [x,y] = [finite("dx_mm")?,finite("dy_mm")?];
        if x == 0.0 && y == 0.0
        {
            return Err(Error::Conflict("반복 피치를 지정하십시오.").at_field("dx_mm"));
        }
        return Ok(());
    }
    let step = finite("step_deg")?;
    if step.abs() <= 0.0 || step.abs() >= 360.0
    {
        return Err(Error::Schema("원형 반복 간격의 절댓값은 0보다 크고 360도보다 작아야 합니다.").at_field("step_deg"));
    }
    let mut angles = included.iter().map(|index| (step*(*index as f64)).rem_euclid(360.0)).collect::<Vec<_>>();
    angles.sort_by(f64::total_cmp);
    angles.push(angles[0]+360.0);
    if angles.windows(2).any(|pair| pair[1]-pair[0] <= 1e-10)
    {
        return Err(Error::Conflict("반복한 회전 위치가 겹칩니다. 개수나 간격을 조정하십시오.").at_field("step_deg"));
    }
    Ok(())
}


const CREATE: &[&str] = &["linear_pattern","circular_pattern"];
const EDIT: &[&str] = &["edit_linear_pattern","edit_circular_pattern","detach_pattern"];

pub(in crate::project) fn is_pattern(operation: &str) -> bool
{
    CREATE.contains(&operation) || EDIT.contains(&operation)
}

pub(in crate::project) fn settings<'a>(document: &'a Value, chosen: &[Value], operation: &str) -> Result<&'a Value>
{
    Ok(&matching_feature(document,chosen,operation)?.head["values"])
}

fn matching_feature<'a>(document: &'a Value, chosen: &[Value], operation: &str) -> Result<Feature<'a>>
{
    let kind = operation.strip_prefix("edit_");
    let mut candidates = features(document)?.into_iter().filter(|pattern| {
        (kind.is_none() || pattern.root["operation"].as_str() == kind) && !chosen.is_empty()
            && chosen.iter().all(|row| identifier(&row["id"]).is_ok_and(|id| pattern.seeds.contains(id) || pattern.copies.contains(id)))
    });
    let first = candidates.next().filter(|_| candidates.next().is_none())
        .ok_or_else(|| Error::Conflict("편집할 반복에 속한 고유한 사본을 선택하세요.").at_field(FIELD))?;
    Ok(first)
}

/// @brief 생성과 설정 편집을 같은 사본 생성기로 계산하고 원래 순번의 이름과 ID를 보존한다.
pub(in crate::project) fn candidate(document: &Value, chosen: &[Value], operation: &str, values: &Value, origin: Uuid)
    -> Result<(Vec<Value>,Vec<Value>,Value)>
{
    if CREATE.contains(&operation)
    {
        let source = chosen.iter().collect::<Vec<_>>();
        let (mut output,copies) = generate(document,&source,&json!(operation),values,origin,&BTreeMap::new())?;
        output.extend(copies.into_iter().map(|(_,row)| row));
        return Ok((chosen.to_vec(),output,json!({"linked_pattern":true})));
    }
    let feature = matching_feature(document,chosen,operation)?;
    let by_id = rows(&document["geometry"]).iter().map(|row| Ok((identifier(&row["id"])?,row)))
        .collect::<Result<BTreeMap<_,_>>>()?;
    let saved = rows(&feature.head["after"]);
    let expected = saved.iter().map(|row| {
        by_id.get(identifier(&row["id"])?).copied()
            .ok_or_else(|| Error::Conflict("반복에 포함된 원본 또는 사본이 삭제되었습니다.").at_field(FIELD))
    }).collect::<Result<Vec<_>>>()?;
    let linked = feature.head["engine"]["linked_pattern"] == true;
    let output = if operation == "detach_pattern"
    {
        expected.iter().map(|row| (*row).clone()).collect()
    }
    else
    {
        if !linked && expected.iter().zip(saved).any(|(a,b)| a["id"].as_str().is_some_and(|id| !feature.seeds.contains(id)) && *a != b)
        {
            return Err(Error::Conflict("과거 독립 복사본이 따로 편집되었습니다.").at_field(FIELD));
        }
        let root = Uuid::parse_str(identifier(&feature.root["id"])?).map_err(|_| Error::Integrity("반복 원본 UUID가 다릅니다."))?;
        let stored = names(document,&feature,&expected)?;
        let source = rows(&feature.root["selection_ids"]).iter().map(|id| {
            by_id.get(identifier(id)?).copied().ok_or(Error::Integrity("반복의 원래 도체를 찾을 수 없습니다."))
        }).collect::<Result<Vec<_>>>()?;
        let (mut result,copies) = generate(document,&source,&feature.root["operation"],values,root,&stored)?;
        for old in &expected
        {
            let id = identifier(&old["id"])?;
            if feature.copies.contains(id) && copies.iter().find(|(_,row)| row["id"] == id).map(|(_,row)| row) != Some(*old)
            {
                protected(document,&feature,id)?;
            }
        }
        result.extend(copies.into_iter().map(|(_,row)| row));
        if linked && expected.iter().copied().eq(&result) && feature.head["values"] == *values
        {
            return Err(Error::Conflict("반복 설정과 배치가 현재 값과 같습니다.").at_field("values"));
        }
        result
    };
    let engine = json!({"linked_pattern":operation != "detach_pattern","pattern_parent":feature.head["id"]});
    Ok((expected.into_iter().cloned().collect(),output,engine))
}

fn names(document: &Value, feature: &Feature<'_>, expected: &[&Value]) -> Result<BTreeMap<String,Value>>
{
    let mut names = BTreeMap::new();
    let mut remember = |row: &Value| -> Result<()> {
        let id = identifier(&row["id"])?;
        if !feature.seeds.contains(id) && let Some(name) = row.get("name")
        {
            names.entry(id.to_owned()).or_insert_with(|| name.clone());
        }
        Ok(())
    };
    for row in expected
    {
        remember(row)?;
    }
    let archived = rows(&document["extensions"][KEY]["records"]);
    let mut ancestor = Some(feature.head);
    let mut visited = BTreeSet::new();
    while let Some(record) = ancestor
    {
        if !visited.insert(identifier(&record["id"])?)
        {
            return Err(Error::Conflict("반복의 이름 보존 경로에 순환 참조가 있습니다.").at_field(FIELD));
        }
        for row in rows(&record["after"]).iter().chain(rows(&record["before"]))
        {
            remember(row)?;
        }
        let parent = &record["engine"]["pattern_parent"];
        ancestor = archived.iter().find(|entry| entry["id"] == *parent);
    }
    Ok(names)
}

enum Transform
{
    Translate {x: f64, y: f64},
    Rotate {pivot: [f64;2], angle: f64, sin: f64, cos: f64},
}

impl Transform
{
    fn parse(kind: &Value, values: &Value, index: usize) -> Result<Self>
    {
        let read = |key: &str| values[key].as_f64().filter(|value| value.is_finite())
            .ok_or_else(|| Error::at_path("E_UNIT", "반복에 유한한 수량이 필요합니다.", key));
        if kind == "linear_pattern"
        {
            return Ok(Self::Translate {x: read("dx_mm")? * index as f64, y: read("dy_mm")? * index as f64});
        }
        let pivot = [read("pivot_x_mm")?, read("pivot_y_mm")?];
        if pivot.iter().any(|coordinate| coordinate.abs() > 1e6)
        {
            return Err(Error::Resource("회전 중심이 좌표 상한을 초과했습니다.").at_field("pivot_x_mm"));
        }
        let angle = read("step_deg")? * index as f64;
        let (sin, cos) = crate::project::precision::transform::rotation_sin_cos(angle);
        Ok(Self::Rotate {pivot, angle, sin, cos})
    }

    fn apply(&self, document: &Value, row: &mut Value) -> Result<()>
    {
        match row["kind"].as_str()
        {
            Some("line_path") =>
            {
                self.point(document, &mut row["start"])?;
                self.point(document, &mut row["end"])?;
            }
            Some("planar_region") =>
            {
                for xy in row["outer"].as_array_mut().into_iter().flatten()
                {
                    self.point(document, xy)?;
                }
                for hole in row["holes"].as_array_mut().into_iter().flatten()
                {
                    for xy in hole.as_array_mut().into_iter().flatten()
                    {
                        self.point(document, xy)?;
                    }
                }
            }
            Some("arc_path" | "pad" | "via") => self.point(document, &mut row["center"])?,
            _ => return Err(Error::Unsupported("이 도체 종류는 연결 반복으로 갱신할 수 없습니다.").at_field(FIELD)),
        }
        if let Self::Rotate {angle, ..} = self
        {
            let field = match row["kind"].as_str()
            {
                Some("arc_path") => Some("start_angle"),
                Some("pad") if row["pad_shape"] == "rectangle" => Some("rotation"),
                _ => None,
            };
            if let Some(field) = field
            {
                let old = value(document, &row[field], "angle", PI / 180.0)?;
                update(&mut row[field], old, old + angle, PI / 180.0)?;
            }
        }
        Ok(())
    }

    fn point(&self, document: &Value, row: &mut Value) -> Result<()>
    {
        let x = value(document, &row[0], "length", 0.001)?;
        let y = value(document, &row[1], "length", 0.001)?;
        let [new_x, new_y] = match *self
        {
            Self::Translate { x: dx, y: dy } => [x + dx, y + dy],
            Self::Rotate {pivot:[px,py], sin, cos, ..} =>
                [px + cos * (x - px) - sin * (y - py), py + sin * (x - px) + cos * (y - py)],
        };
        update(&mut row[0], x, new_x, 0.001)?;
        update(&mut row[1], y, new_y, 0.001)
    }
}

fn value(document: &Value, raw: &Value, dimension: &str, scale: f64) -> Result<f64>
{
    scalar(document, raw, dimension)?.map(|number| number / scale).filter(|number| number.abs() <= 1e6)
        .ok_or(Error::Conflict("미정이거나 범위를 벗어난 수량은 반복 배치를 계산할 수 없습니다.").at_field(FIELD))
}

fn update(raw: &mut Value, previous: f64, changed: f64, scale: f64) -> Result<()>
{
    if changed == previous
    {
        return Ok(());
    }
    if raw.get("parameter_id").is_some()
    {
        return Err(Error::Conflict("매개변수에 연결된 치수입니다. 해당 매개변수를 편집하십시오.").at_field(FIELD));
    }
    if changed.abs() > 1e6 || !changed.is_finite()
    {
        return Err(Error::Resource("연결 반복의 좌표/치수 상한을 초과했습니다.").at_field(FIELD));
    }
    let si = changed * scale;
    if raw["value_si"].as_f64() != Some(si)
    {
        raw["value_si"] = json!(si + 0.0);
        raw["status"] = json!("user_entered");
    }
    Ok(())
}
