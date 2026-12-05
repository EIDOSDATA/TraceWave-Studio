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
        if current["operation"] == "detach_pattern" || current["engine"]["linked_pattern"] != true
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
    Ok(features(document)?.iter().any(|feature| feature.seeds.contains(id)))
}

/// @brief 반복의 의존 순서로 사본을 평가하며 공통 ID와 원래 출처를 원자적으로 유지한다.
pub(super) fn propagate(before: &Value, after: &mut Value) -> Result<Vec<Uuid>>
{
    let mut pending = features(before)?;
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
    let values = &feature.head["values"];
    let count = values["count"].as_f64().filter(|count| count.fract() == 0.0 && *count >= 2.0
        && *count <= (16 / feature.seeds.len()) as f64)
        .ok_or(Error::Resource("반복 수는 결과 객체를 포함해 최대 16개여야 합니다.").at_field("count"))? as usize;
    let excluded: BTreeSet<_> = rows(&values["excluded_instances"]).iter().filter_map(Value::as_u64).collect();
    let root = Uuid::parse_str(identifier(&feature.root["id"])?).map_err(|_| Error::Integrity("반복 원본 UUID가 올바르지 않습니다."))?;
    let source = rows(&feature.root["selection_ids"]).iter().map(identifier).collect::<Result<Vec<_>>>()?;
    let mut seen = source.iter().map(|&id| Ok((id, BTreeSet::from([canonical_hash(&current[id])?]))))
        .collect::<Result<BTreeMap<_, _>>>()?;
    let mut patches = Vec::new();
    let mut actual = BTreeSet::new();
    for index in 1..count
    {
        if excluded.contains(&((index + 1) as u64))
        {
            continue;
        }
        let step = Transform::parse(&feature.root["operation"], values, index)?;
        let assigned = |id: &str| Uuid::new_v5(&root, format!("pattern:{index}:{id}").as_bytes());
        for id in &source
        {
            let mut row = current[*id].clone();
            step.apply(document, &mut row)?;
            if !seen.get_mut(id).expect("검증한 반복 원본").insert(canonical_hash(&row)?)
            {
                return Err(Error::Conflict("반복해도 기존과 같은 위치와 형상이 있습니다.").at_field(FIELD));
            }
            let identity = assigned(id);
            let key = identity.to_string();
            if !feature.copies.contains(key.as_str()) || !actual.insert(key.clone())
            {
                return Err(Error::Integrity("반복의 예약 사본 UUID가 보존 이력과 다릅니다.").at_field(FIELD));
            }
            row["id"] = json!(identity);
            if row.get("pad_ids").is_some()
            {
                row["pad_ids"] = json!(rows(&row["pad_ids"]).iter().map(|pad| {
                    let pad = identifier(pad)?;
                    if !feature.seeds.contains(pad)
                    {
                        return Err(Error::Conflict("비아와 연결 패드를 함께 반복으로 선택하세요.").at_field(FIELD));
                    }
                    Ok(assigned(pad))
                }).collect::<Result<Vec<_>>>()?);
            }
            if let Some(name) = current[&key].get("name")
            {
                row["name"] = name.clone();
            }
            else
            {
                row.as_object_mut().ok_or(Error::Integrity("반복 사본 원본의 형식이 다릅니다."))?.remove("name");
            }
            patches.push((identity, row));
        }
    }
    if actual.len() != feature.copies.len()
    {
        return Err(Error::Integrity("갱신한 반복 사본의 수가 보존 이력과 다릅니다.").at_field(FIELD));
    }
    Ok(patches)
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
        let read = |key: &str| values[key].as_f64().filter(|value| value.abs() <= 1e6)
            .ok_or_else(|| Error::at_path("E_SCHEMA", "반복에 유한한 수량이 필요합니다.", key));
        if kind == "linear_pattern"
        {
            return Ok(Self::Translate {x: read("dx_mm")? * index as f64, y: read("dy_mm")? * index as f64});
        }
        let pivot = [read("pivot_x_mm")?, read("pivot_y_mm")?];
        let angle = read("step_deg")? * index as f64;
        let reduced = angle - (angle / 360.0).round_ties_even() * 360.0;
        let (sin, cos) = match reduced
        {
            0.0 => (0.0, 1.0),
            90.0 => (1.0, 0.0),
            -90.0 => (-1.0, 0.0),
            180.0 | -180.0 => (0.0, -1.0),
            _ =>
            {
                let radians = reduced * (PI / 180.0);
                (radians.sin(), radians.cos())
            }
        };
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
