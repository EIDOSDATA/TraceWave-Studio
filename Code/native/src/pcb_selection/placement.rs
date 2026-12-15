//! @brief 층을 바꿀 때 기존 도체·비아를 보존하고 급전 접면을 명시적으로 검토한다.

use super::{Error, Result, Value, json, list};
use super::preview::{decision, number, quantity, strict, text, uuid};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[cfg(test)]
mod tests;

pub(super) fn update_ports(document: &Value, updates: Option<&Value>, decisions: &mut Vec<Value>)
    -> Result<(Vec<Value>, BTreeSet<Uuid>)>
{
    let mut ports = list(&document["ports"])?.to_vec();
    let updates = updates.map_or(Ok(&[][..]), list)?;
    if updates.len() > 12
    {
        return Err(Error::Schema("포트 좌표 변경은 최대 12개 목록이어야 합니다."));
    }
    let mut updated = BTreeSet::new();
    for entry in updates
    {
        strict(entry, &["id", "start_mm", "stop_mm", "reason"], &[])?;
        let id = uuid(&entry["id"])?;
        let port = ports.iter_mut().find(|port| port["id"] == json!(id)).ok_or(Error::Schema("변경할 기존 포트가 없습니다."))?;
        if !updated.insert(id)
        {
            return Err(Error::Schema("급전 좌표를 변경할 포트 ID가 중복됩니다."));
        }
        let reason = text(&entry["reason"], 1024)?;
        let mut coordinates = json!({});
        let mut missing = false;
        for (endpoint, key) in [("start", "start_mm"), ("stop", "stop_mm")]
        {
            let values = list(&entry[key])?;
            if values.len() != 3
            {
                return Err(Error::Schema("급전의 양 끝점에 각각 mm 좌표 세 개가 필요합니다."));
            }
            let values = values.iter().map(|value| {
                let si = number(value, false, true)?.map(|value| value * 0.001);
                missing |= si.is_none();
                Ok(quantity(si, "length", "mm", "user_entered", None))
            }).collect::<Result<Vec<_>>>()?;
            coordinates[endpoint] = json!(values);
        }
        decisions.push(decision("ports", id, "excitation_box", &coordinates,
            if missing {"missing"} else {"user_override"}, reason, [None,None])?);
        port["excitation_box"] = coordinates;
    }
    Ok((ports, updated))
}

/// @brief 같은 접면 판정에서 나온 시작점과 끝점의 기대 높이만 화면 안내용으로 분리한다.
pub(super) fn review(
    before: &Value, after: &Value, updated_ports: &BTreeSet<Uuid>, issues: &mut Vec<Value>,
    surfaces_mm: &mut BTreeMap<Uuid, [Option<f64>; 2]>,
) -> Result<(Vec<Uuid>, bool)>
{
    let previous = indexed(&before["stackup"])?;
    let layers = indexed(&after["stackup"])?;
    let shapes = indexed(&after["geometry"])?;
    let ports = list(&after["ports"])?;
    for shape in list(&after["geometry"])?
    {
        if let Some(blocker) = check_layer_reference(&layers, &shapes, shape)?
        {
            issues.push(blocker);
            return Ok((Vec::new(), false));
        }
    }
    for port in ports
    {
        if !updated_ports.contains(&uuid(&port["id"])?)
        {
            continue;
        }
        let point = |endpoint: &str| -> Result<_> {
            list(&port["excitation_box"][endpoint])?.iter().map(|value| scalar(after, value, "length")).collect::<Result<Vec<_>>>()
        };
        let start = point("start")?;
        if start.iter().all(Option::is_some) && start == point("stop")?
        {
            issues.push(json!({"code":"E_PORT","severity":"blocker","message":"급전 영역의 두 끝점은 같을 수 없습니다.",
                "details":{"field_path":format!("ports.{}.excitation_box",uuid(&port["id"])?)}}));
            return Ok((Vec::new(), false));
        }
    }
    let mut moved = Vec::new();
    for (id, old) in previous
    {
        if let Some(updated) = layers.get(&id) && !same_interval(interval(before, old)?, interval(after, updated)?)
        {
            moved.push(id);
        }
    }
    for shape in list(&after["geometry"])?
    {
        if shape["kind"] == "via" && (moved.contains(&uuid(&shape["layer_id"])?) || moved.contains(&uuid(&shape["end_layer_id"])?))
        {
            issues.push(json!({"code":"via_span_changed","severity":"warning","object_id":shape["id"],
                "message":"비아의 층 간 span이 변경됩니다. 끝층과 패드 참조를 보존하며 CAD 접촉 검사가 추가로 필요합니다."}));
        }
    }
    for port in ports
    {
        let id = uuid(&port["id"])?;
        let attached = ["reference_geometry_id", "positive_geometry_id"].map(|field| {
            let geometry = uuid(&port[field])?;
            let shape = shapes.get(&geometry).ok_or(Error::Geometry("급전이 참조한 도체가 없습니다."))?;
            uuid(&shape["layer_id"])
        });
        let [lower, upper] = attached;
        let [lower, upper] = [lower?, upper?];
        if [lower, upper].iter().any(|layer| moved.contains(layer)) && port.get("excitation_box").is_some() && !updated_ports.contains(&id)
        {
            issues.push(json!({"code":"port_coordinates_require_review","severity":"blocker","object_id":id,
                "message":"급전 도체의 z 위치/두께가 바뀝니다. port_updates에 급전 좌표와 이유를 명시하십시오."}));
        }
        if updated_ports.contains(&id)
        {
            for (index, endpoint, layer) in [(0, "start", lower), (1, "stop", upper)]
            {
                let surface = surface(after, layers[&layer], &layers)?;
                let z = scalar(after, &port["excitation_box"][endpoint][2], "length")?;
                match (surface, z)
                {
                    (Some(surface), Some(z)) if (surface - z).abs() > 1e-11 =>
                    {
                        surfaces_mm.entry(id).or_default()[index] = Some(surface / 0.001);
                        issues.push(json!({
                            "code":"port_not_on_selected_layer","severity":"blocker","object_id":id,"endpoint":endpoint,
                            "message":"명시한 급전 z 좌표가 새 적층의 유전체/도체 접면과 다릅니다."}));
                    }
                    (None, _) | (_, None) => issues.push(json!({"code":"port_surface_unresolved","severity":"warning","object_id":id,
                        "message":"미정 치수 또는 미지원 sheet 접면입니다. 급전의 해석 유효성은 아직 확인되지 않았습니다."})),
                    _ => (),
                }
            }
        }
    }
    Ok((moved, true))
}

fn check_layer_reference(layers: &BTreeMap<Uuid, &Value>, shapes: &BTreeMap<Uuid, &Value>, shape: &Value) -> Result<Option<Value>>
{
    let id = uuid(&shape["id"])?;
    let blocker = |code, field: &str, message| {
        json!({"code":code,"severity":"blocker","message":message,"details":{"field_path":format!("geometry.{id}.{field}")}})
    };
    let missing_layer = |field| blocker("E_SCHEMA", field, "참조한 설계 객체가 없거나 제거되었습니다.");
    let Some(layer) = layers.get(&uuid(&shape["layer_id"])?) else
    {
        return Ok(Some(missing_layer("layer_id")));
    };
    if layer["role"] != "conductor"
    {
        return Ok(Some(blocker("E_GEOMETRY", "layer_id", "도체 패턴은 conductor 층에 속해야 합니다.")));
    }
    if shape["kind"] != "via"
    {
        return Ok(None);
    }
    let Some(end) = layers.get(&uuid(&shape["end_layer_id"])?) else
    {
        return Ok(Some(missing_layer("end_layer_id")));
    };
    let order = |layer: &Value| layer["order"].as_u64().ok_or(Error::Schema("층의 적층 순서가 필요합니다."));
    let limits = order(layer)?..=order(end)?;
    if end["role"] != "conductor" || limits.start() >= limits.end()
    {
        return Ok(Some(blocker("E_GEOMETRY", "end_layer_id", "비아는 아래쪽 도체층에서 위쪽 도체층으로 연결해야 합니다.")));
    }
    for pad in list(&shape["pad_ids"])?
    {
        let pad = shapes.get(&uuid(pad)?).ok_or(Error::Geometry("비아의 연결 패드 참조가 없습니다."))?;
        let Some(layer) = layers.get(&uuid(&pad["layer_id"])?) else
        {
            return Ok(Some(json!({"code":"E_SCHEMA","severity":"blocker","message":"참조한 설계 객체가 없거나 제거되었습니다.",
                "details":{"field_path":format!("geometry.{}.layer_id",uuid(&pad["id"])?)}})));
        };
        if pad["kind"] != "pad" || !limits.contains(&order(layer)?)
        {
            return Ok(Some(blocker("E_GEOMETRY", "pad_ids", "비아 패드가 연결 층 범위를 벗어났습니다.")));
        }
    }
    Ok(None)
}

pub(super) fn scalar(document: &Value, value: &Value, dimension: &str) -> Result<Option<f64>>
{
    let quantity = if let Some(id) = value["parameter_id"].as_str()
    {
        &document["parameters"][id]["quantity"]
    }
    else
    {
        value
    };
    if quantity["dimension"] != dimension
    {
        return Err(Error::Unit("선택에 사용한 프로젝트 수량의 단위 차원이 다릅니다."));
    }
    number(&quantity["value_si"], false, true)
}

fn interval(document: &Value, layer: &Value) -> Result<[Option<f64>; 2]>
{
    Ok([scalar(document, &layer["z_min"], "length")?, scalar(document, &layer["thickness"], "length")?])
}

fn same_interval(left: [Option<f64>; 2], right: [Option<f64>; 2]) -> bool
{
    left.into_iter().zip(right).all(|(left,right)| match (left, right)
    {
        (Some(left), Some(right)) => (left - right).abs() <= (1e-12 * left.abs().max(right.abs())).max(1e-12),
        _ => left == right,
    })
}

fn surface(document: &Value, layer: &Value, layers: &BTreeMap<Uuid, &Value>) -> Result<Option<f64>>
{
    let [Some(lower), Some(thickness)] = interval(document, layer)? else
    {
        return Ok(None);
    };
    let mut surfaces = Vec::new();
    for other in layers.values().filter(|other| other["role"] == "dielectric")
    {
        if let [Some(bottom), Some(height)] = interval(document, other)?
        {
            if (lower - (bottom + height)).abs() <= 1e-11
            {
                surfaces.push(lower);
            }
            if (lower + thickness - bottom).abs() <= 1e-11
            {
                surfaces.push(lower + thickness);
            }
        }
    }
    Ok(surfaces.as_slice().first().copied().filter(|_| surfaces.len() == 1))
}

fn indexed(collection: &Value) -> Result<BTreeMap<Uuid, &Value>>
{
    let items = list(collection)?;
    let indexed: BTreeMap<_,_> = items.iter().map(|row| Ok((uuid(&row["id"])?, row))).collect::<Result<_>>()?;
    if indexed.len() != items.len()
    {
        return Err(Error::Geometry("설계 객체의 ID가 중복됩니다."));
    }
    Ok(indexed)
}
