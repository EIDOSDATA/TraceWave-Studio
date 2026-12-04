//! @brief 물리 적층, 대상 형상과 급전의 미정 입력을 목적별로 보고한다.

use super::{Error, Result, Value, json, list};
use super::materials::TOTAL_TAN_DELTA_MODEL;
use super::placement::scalar;
use super::preview::uuid;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(super) fn checks(document: &Value) -> Result<Value>
{
    let layers = list(&document["stackup"])?;
    let shapes = list(&document["geometry"])?;
    let mut board = Vec::new();
    if document["board"].is_null()
    {
        board.push(diagnostic("E_GEOMETRY", "board", "기판 형상이 필요합니다."));
    }
    else
    {
        for field in ["width", "height"]
        {
            require(document, &document["board"]["outline"][field], "length", &format!("board.outline.{field}"), "E_SCHEMA", &mut board)?;
        }
    }
    let mut stack = Vec::new();
    if layers.is_empty()
    {
        stack.push(diagnostic("E_GEOMETRY", "stackup", "물리 적층이 필요합니다."));
    }
    for layer in layers
    {
        let id = uuid(&layer["id"])?;
        for field in ["z_min", "thickness"]
        {
            require(document, &layer[field], "length", &format!("stackup.{id}.{field}"), "E_SCHEMA", &mut stack)?;
        }
    }
    let mut report = json!({"solver_ready":false});
    for (purpose, inclusion) in [("geometry", None), ("step", Some("include_in_export")), ("em", Some("include_in_em"))]
    {
        let included: Vec<_> = shapes.iter().filter(|shape| inclusion.is_none_or(|field| shape[field] == true)).collect();
        let mut checks = board.clone();
        if included.is_empty()
        {
            checks.push(diagnostic("E_GEOMETRY", "geometry", "목적에 포함할 도체 패턴이 필요합니다."));
        }
        for shape in &included
        {
            shape_checks(document, shape, inclusion.is_some(), &mut checks)?;
        }
        if inclusion.is_some()
        {
            checks.extend(stack.iter().cloned());
        }
        if purpose == "em"
        {
            let used = material_checks(document, layers, &included, &mut checks)?;
            port_checks(document, &included, &used, &mut checks)?;
        }
        report[purpose] = json!({"input_status":if checks.is_empty() {"valid"} else {"incomplete"},
            "diagnostic_count":checks.len(),"diagnostics":&checks[..checks.len().min(16)],"diagnostics_truncated":checks.len()>16});
    }
    Ok(report)
}

fn shape_checks(document: &Value, shape: &Value, physical: bool, checks: &mut Vec<Value>) -> Result<()>
{
    let prefix = format!("geometry.{}", uuid(&shape["id"])?);
    let kind = shape["kind"].as_str().ok_or(Error::Schema("도체 형상의 종류가 필요합니다."))?;
    if matches!(kind, "line_path" | "arc_path")
    {
        require(document, &shape["width"], "length", &format!("{prefix}.width"), "E_SCHEMA", checks)?;
    }
    if kind == "planar_region"
    {
        let loops = std::iter::once(&shape["outer"]).chain(list(&shape["holes"])?);
        for (index, loop_) in loops.enumerate()
        {
            for (point, values) in list(loop_)?.iter().enumerate()
            {
                vector(document, values, &format!("{prefix}.loop[{index}][{point}]"), "E_SCHEMA", checks)?;
            }
        }
    }
    else
    {
        let named: &[&str] = if kind == "line_path" {&["start", "end"]} else {&["center"]};
        for field in named
        {
            vector(document, &shape[*field], &format!("{prefix}.{field}"), "E_SCHEMA", checks)?;
        }
    }
    match kind
    {
        "arc_path" =>
        {
            require(document, &shape["radius"], "length", &format!("{prefix}.radius"), "E_SCHEMA", checks)?;
            for field in ["start_angle", "sweep_angle"]
            {
                require(document, &shape[field], "angle", &format!("{prefix}.{field}"), "E_SCHEMA", checks)?;
            }
        }
        "pad" =>
        {
            vector(document, &shape["size"], &format!("{prefix}.size"), "E_SCHEMA", checks)?;
            require(document, &shape["rotation"], "angle", &format!("{prefix}.rotation"), "E_SCHEMA", checks)?;
        }
        "via" =>
        {
            for field in ["finished_hole_diameter", "plating_thickness"]
            {
                require(document, &shape[field], "length", &format!("{prefix}.{field}"), "E_SCHEMA", checks)?;
            }
            if physical && list(&shape["pad_ids"])?.len() < 2
            {
                checks.push(diagnostic("E_CONNECTIVITY", &format!("{prefix}.pad_ids"), "비아 양끝에 연결할 실제 패드를 지정하십시오."));
            }
        }
        "line_path" | "planar_region" => (),
        _ => return Err(Error::Unsupported("적층 검토가 지원하는 도체 의미 형식이 아닙니다.")),
    }
    Ok(())
}

fn material_checks<'a>(document: &'a Value, layers: &[Value], shapes: &[&Value], checks: &mut Vec<Value>)
    -> Result<BTreeMap<Uuid, &'a Value>>
{
    let mut roles = BTreeMap::new();
    for layer in layers
    {
        if layer["material_id"].is_null()
        {
            checks.push(diagnostic("E_MATERIAL_UNKNOWN", &format!("stackup.{}.material_id", uuid(&layer["id"])?),
                "층에 명시적 물성 모델이 필요합니다."));
        }
        else
        {
            let flags = roles.entry(uuid(&layer["material_id"])?).or_insert([false; 3]);
            flags[usize::from(layer["role"] == "conductor")] = true;
        }
    }
    for shape in shapes
    {
        let id = uuid(&shape["id"])?;
        let via = shape["kind"] == "via";
        if shape["net_id"].is_null()
        {
            checks.push(diagnostic("E_CONNECTIVITY", &format!("geometry.{id}.net_id"), "도체의 의도된 net을 지정해야 합니다."));
        }
        if !shape["material_ref"].is_null()
        {
            let flags = roles.entry(uuid(&shape["material_ref"])?).or_insert([false; 3]);
            flags[1] = true;
            flags[2] |= via;
        }
        else if via
        {
            checks.push(diagnostic("E_MATERIAL_UNKNOWN", &format!("geometry.{id}.material_ref"), "비아 도금 재료를 명시하십시오."));
        }
    }
    let materials = list(&document["materials"])?;
    let mut used = BTreeMap::new();
    for (id, [dielectric, conductor, volume]) in roles
    {
        let material = materials.iter().find(|material| material["id"] == json!(id)).ok_or(Error::Schema("층 또는 도체에 지정한 재료가 없습니다."))?;
        let total_loss = material["model"] == TOTAL_TAN_DELTA_MODEL;
        used.insert(id, material);
        if total_loss && conductor
        {
            checks.push(diagnostic("E_UNSUPPORTED", &format!("materials.{id}.model"), "총 손실 탄젠트 모델은 유전체 전용이며 도체에 사용할 수 없습니다."));
            continue;
        }
        for (field, dimension, consumes) in [("conductivity", "conductivity", !total_loss),
            ("epsilon_r", "dimensionless", dielectric || volume), ("tan_delta", "dimensionless", dielectric)]
        {
            if consumes
            {
                require(document, &material[field], dimension, &format!("materials.{id}.{field}"), "E_MATERIAL_UNKNOWN", checks)?;
            }
        }
        for field in ["min", "max"]
        {
            require(document, &material["validity_hz"][field], "frequency", &format!("materials.{id}.validity_hz.{field}"), "E_MATERIAL_RANGE", checks)?;
        }
    }
    Ok(used)
}

fn port_checks(document: &Value, shapes: &[&Value], materials: &BTreeMap<Uuid, &Value>, checks: &mut Vec<Value>) -> Result<()>
{
    let ports = list(&document["ports"])?;
    if ports.is_empty()
    {
        checks.push(diagnostic("E_PORT", "ports", "단일 급전 포트가 필요합니다."));
    }
    let included: BTreeSet<_> = shapes.iter().map(|shape| uuid(&shape["id"])).collect::<Result<_>>()?;
    for port in ports
    {
        let prefix = format!("ports.{}", uuid(&port["id"])?);
        if let Some(excitation) = port.get("excitation_box")
        {
            for field in ["start", "stop"]
            {
                vector(document, &excitation[field], &format!("{prefix}.excitation_box.{field}"), "E_PORT", checks)?;
            }
        }
        else
        {
            checks.push(diagnostic("E_PORT", &format!("{prefix}.excitation_box"), "실제 급전 시작/끝 좌표를 지정해야 합니다."));
        }
        require(document, &port["resistance"], "impedance", &format!("{prefix}.resistance"), "E_PORT", checks)?;
        for field in ["min", "max"]
        {
            require(document, &port["validity_hz"][field], "frequency", &format!("{prefix}.validity_hz.{field}"), "E_PORT", checks)?;
        }
        if !included.contains(&uuid(&port["positive_geometry_id"])?) || !included.contains(&uuid(&port["reference_geometry_id"])?)
        {
            checks.push(diagnostic("E_PORT", &prefix, "포트의 두 도체를 EM 모델에 포함해야 합니다."));
        }
        let range = |entry: &Value| -> Result<_> {Ok([
            scalar(document, &entry["validity_hz"]["min"], "frequency")?,
            scalar(document, &entry["validity_hz"]["max"], "frequency")?,
        ])};
        let port_band = range(port)?;
        for (id, material) in materials
        {
            if let ([Some(a), Some(b)], [Some(low), Some(high)]) = (port_band, range(material)?) && (a < low || b > high)
            {
                checks.push(diagnostic("E_MATERIAL_RANGE", &format!("materials.{id}.validity_hz"),
                    "포트 검증 대역이 재료 모델의 유효 대역을 벗어납니다."));
            }
        }
    }
    Ok(())
}

fn vector(document: &Value, vector: &Value, path: &str, code: &str, checks: &mut Vec<Value>) -> Result<()>
{
    for (index, item) in list(vector)?.iter().enumerate()
    {
        require(document, item, "length", &format!("{path}[{index}]"), code, checks)?;
    }
    Ok(())
}

fn require(document: &Value, value: &Value, dimension: &str, field: &str, code: &str, checks: &mut Vec<Value>) -> Result<()>
{
    if scalar(document, value, dimension)?.is_none()
    {
        checks.push(diagnostic(code, field, "해당 목적에 필요한 입력이 미정입니다."));
    }
    Ok(())
}

fn diagnostic(code: &str, field: &str, message: &str) -> Value
{
    json!({"code":code,"severity":"blocking","message_ko":message,"entity_ids":[],"field_paths":[field],
        "details":{"field_path":field},"suggested_actions":["현재 상태와 오류 원인을 확인한 후 다시 요청하십시오."],"recoverable":true})
}
