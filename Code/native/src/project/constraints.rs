//! @brief 일반 편집에서 이미 저장한 스케치 관계와 구동 치수의 물리값을 확인한다.

pub(crate) mod sketch;
mod sketch_model;

use super::design_validation::scalar;
use crate::{Error, Result, canonical_bytes};
use serde_json::{Value, json};
use sketch_model::{Model, Shape, distance, dot};
use std::collections::BTreeSet;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use uuid::Uuid;

const SKETCH: &str = "rfad.sketch-constraints";
const SMART: &str = "rfad.smart-dimensions";
const TOLERANCE: f64 = 1e-7;

/// @brief 편집 사본의 기존 관계만 평가하고 원본 구속과 치수 레코드는 그대로 둔다.
pub(super) fn validate(document: &Value) -> Result<()>
{
    if let Some(sketch) = document["extensions"].get(SKETCH)
    {
        sketch_groups(document, sketch)?;
    }
    if let Some(smart) = document["extensions"].get(SMART)
    {
        smart_dimensions(document, smart)?;
    }
    Ok(())
}

fn sketch_groups(document: &Value, value: &Value) -> Result<()>
{
    let groups = value["groups"].as_array().filter(|groups| value["schema"] == "rfad.sketch-constraints/0.1"
        && (1..=16).contains(&groups.len()))
        .ok_or(Error::Resource("스케치 관계의 버전 또는 저장 상한을 확인하세요.").at_field(SKETCH))?;
    if canonical_bytes(value)?.len() > 96 * 1024
    {
        return Err(Error::Resource("스케치 관계의 버전 또는 저장 상한을 확인하세요.").at_field(SKETCH));
    }
    let model = Model::new(document);
    let mut previous = "";
    let mut count = 0;
    for group in groups
    {
        let id = identity(&group["id"], SKETCH)?;
        if id <= previous
        {
            return Err(Error::Integrity("스케치 구속 ID의 중복이나 순서를 확인하세요.").at_field(SKETCH));
        }
        previous = id;
        let selection = group["selection_ids"].as_array().filter(|ids| (1..=12).contains(&ids.len()))
            .ok_or(Error::Resource("스케치에는 선·원호·패드 1~12개를 선택하세요.").at_field("selection_ids"))?;
        let unique = selection.iter().map(|id| identity(id, "selection_ids")).collect::<Result<BTreeSet<_>>>()?;
        if unique.len() != selection.len()
        {
            return Err(Error::Conflict("스케치 객체를 중복 선택했습니다.").at_field("selection_ids"));
        }
        let datum = &group["datum"];
        if !selection.contains(&datum["id"]) || !matches!(group["axis"].as_str(), Some("x" | "y"))
        {
            return Err(Error::Conflict("선택한 객체의 기준점과 X 또는 Y 기준축을 지정하세요.").at_field("datum"));
        }
        for selected in selection
        {
            model.shape(selected)?;
        }
        model.location(datum)?;
        for kind in ["constraints", "protected"]
        {
            let relations = group[kind].as_array().ok_or(Error::Schema("스케치 관계는 목록이어야 합니다.").at_field(SKETCH))?;
            count += relations.len();
            if count > 512
            {
                return Err(Error::Resource("스케치 관계의 최대 저장 수를 초과했습니다.").at_field(SKETCH));
            }
            for relation in relations
            {
                let (kind, refs) = relation_fields(relation)?;
                if !refs.iter().any(|anchor| selection.contains(&anchor["id"]))
                {
                    return Err(Error::Schema("보존된 관계가 스케치 선택과 연결되어야 합니다.").at_field("constraints"));
                }
                let result = relation_residual(&model, relation, kind, refs);
                if !result.is_ok_and(|delta| delta.into_iter().all(|value| value.is_finite() && value.abs() <= TOLERANCE))
                {
                    return Err(Error::Diagnostic {code: "E_CONFLICT", message: "스케치의 보존 관계와 충돌합니다. 구속을 확인하세요.",
                        details: json!({"field_path":"constraints", "sketch": group["name"], "relation":kind})});
                }
            }
        }
    }
    Ok(())
}

fn relation_fields(row: &Value) -> Result<(&str, &[Value])>
{
    let kind = row["kind"].as_str().unwrap_or_default();
    let (count, fields): (usize, &[&str]) = match kind
    {
        "fixed" | "angle" => (1, &["value", "axis"]),
        "offset" => (2, &["value", "axis"]),
        "scalar" => (1, &["field", "value"]),
        "length" => (1, &["value"]),
        "parallel" | "perpendicular" => (1, &["axis"]),
        "coincident" | "point_on_line" | "tangent" | "equal_length" | "equal_radius"
            | "concentric" | "lines_parallel" | "lines_perpendicular" => (2, &[]),
        "midpoint" => (3, &[]),
        "mirror_points" => (3, &["axis"]),
        "contact" => (1, &["port_id", "end"]),
        _ => return Err(Error::Schema("지원하지 않는 스케치 관계입니다.").at_field("constraints")),
    };
    if row.as_object().is_none_or(|object| object.len() != fields.len() + 2 || fields.iter().any(|key| !object.contains_key(*key)))
    {
        return Err(Error::Schema("스케치 관계의 필드가 다릅니다.").at_field("constraints"));
    }
    let refs = row["refs"].as_array().filter(|refs| refs.len() == count)
        .ok_or(Error::Schema("관계의 기준점 수를 확인하세요.").at_field("constraints"))?;
    for reference in refs
    {
        identity(&reference["id"], "sketch.anchor.id")?;
        if !matches!(reference["point"].as_str(), Some("start" | "end" | "center"))
        {
            return Err(Error::Schema("선택한 스케치 기준점 종류가 올바르지 않습니다.").at_field("datum"));
        }
    }
    if fields.contains(&"value") && row["value"].as_f64().is_none_or(|value| !value.is_finite() || value.abs() > 1e6)
    {
        return Err(Error::Schema("스케치 기준값의 유한 범위를 확인하세요.").at_field("constraints.value"));
    }
    if fields.contains(&"axis") && !matches!(row["axis"].as_str(), Some("x" | "y"))
    {
        return Err(Error::Schema("스케치 기준축은 X 또는 Y입니다.").at_field("axis"));
    }
    Ok((kind, refs))
}

/// @brief 원래 기하 관계의 잔차를 길이 또는 라디안으로 계산한다.
fn relation_residual(model: &Model<'_>, row: &Value, kind: &str, refs: &[Value]) -> Result<[f64; 2]>
{
    let coordinates = refs.iter().map(|reference| model.location(reference)).collect::<Result<Vec<_>>>()?;
    let shape = |index: usize| model.shape(&refs[index]["id"]);
    let orientation = |index: usize| shape(index)?.orientation(&refs[index]["point"]);
    let value = row["value"].as_f64().unwrap_or_default();
    let axis = usize::from(row["axis"] != "x");
    let p = coordinates[0];
    let scalar = match kind
    {
        "contact" => model.contact(row, &refs[0], shape(0)?)?,
        "scalar" =>
        {
            let delta = shape(0)?.field(row["field"].as_str().unwrap_or_default())? - value;
            match row["field"].as_str()
            {
                Some("start" | "rotation") => wrapped(delta),
                _ => delta,
            }
        }
        "fixed" => p[axis] - value,
        "offset" => p[axis] - coordinates[1][axis] - value,
        "coincident" => return Ok(subtraction(p, coordinates[1])),
        "midpoint" =>
        {
            let a = coordinates[1];
            let b = coordinates[2];
            return Ok([p[0] - (a[0] + b[0]) / 2.0, p[1] - (a[1] + b[1]) / 2.0]);
        }
        "mirror_points" =>
        {
            if refs.iter().map(|reference| reference["id"].as_str()).collect::<BTreeSet<_>>().len() != 3
            {
                return Err(Error::Schema("대칭점 두 개와 별도 기준점이 필요합니다.").at_field("constraints"));
            }
            let q = coordinates[1];
            let origin = coordinates[2];
            let normal = 1 - axis;
            return Ok([p[axis] - q[axis], (p[normal] + q[normal]) / 2.0 - origin[normal]]);
        }
        "tangent" => (orientation(0)? - orientation(1)?).sin(),
        "point_on_line" =>
        {
            let (start, end) = shape(1)?.line()?;
            let [x, y] = subtraction(end, start);
            let [px, py] = subtraction(p, start);
            let length = x.hypot(y);
            let position = dot([x, y], [px, py]) / length;
            let normal = (x * py - y * px) / length;
            let outside = 0.0f64.max(-position).max(position - length);
            if outside > 0.0
            {
                outside.hypot(normal)
            }
            else
            {
                normal
            }
        }
        "concentric" | "equal_radius" =>
        {
            let (Shape::Arc {radius: a, ..}, Shape::Arc {radius: b, ..}) = (shape(0)?, shape(1)?) else
            {
                return Err(Error::Schema("두 원호의 중심을 선택하세요.").at_field("constraints"));
            };
            if refs[0]["id"] == refs[1]["id"] || refs.iter().any(|reference| reference["point"] != "center")
            {
                return Err(Error::Schema("서로 다른 두 원호의 중심을 선택하세요.").at_field("constraints"));
            }
            if kind == "concentric"
            {
                return Ok(subtraction(p, coordinates[1]));
            }
            a - b
        }
        "equal_length" | "lines_parallel" | "lines_perpendicular" =>
        {
            if refs[0]["id"] == refs[1]["id"]
            {
                return Err(Error::Schema("서로 다른 두 스케치 객체를 선택하세요.").at_field("constraints"));
            }
            let a = shape(0)?.line()?;
            let b = shape(1)?.line()?;
            match kind
            {
                "equal_length" => distance(a.0, a.1) - distance(b.0, b.1),
                "lines_parallel" => (orientation(0)? - orientation(1)?).sin(),
                _ => (orientation(0)? - orientation(1)?).cos(),
            }
        }
        "length" | "angle" | "parallel" | "perpendicular" =>
        {
            let (start, end) = shape(0)?.line()?;
            let delta = subtraction(end, start);
            match kind
            {
                "length" => delta[0].hypot(delta[1]) - value,
                "angle" => wrapped(delta[1].atan2(delta[0]) - axis as f64 * FRAC_PI_2 - value),
                "parallel" => delta[1 - axis],
                _ => delta[axis],
            }
        }
        _ => return Err(Error::Schema("지원하지 않는 스케치 관계입니다.").at_field("constraints")),
    };
    Ok([scalar, 0.0])
}

fn smart_dimensions(document: &Value, extension: &Value) -> Result<()>
{
    let entries = extension["items"].as_array().filter(|entries| extension["schema"] == "rfad.smart-dimensions/0.1"
        && (1..=64).contains(&entries.len()))
        .ok_or(Error::Resource("스마트 치수 버전 또는 최대 64개 보존 범위를 확인하세요.").at_field(SMART))?;
    let mut pairs = BTreeSet::new();
    let mut previous = "";
    for item in entries
    {
        let id = identity(&item["id"], SMART)?;
        if id <= previous
        {
            return Err(Error::Integrity("스마트 치수 ID의 중복이나 순서를 확인하세요.").at_field(SMART));
        }
        previous = id;
        let anchors = &item["anchors"];
        let kind = anchors["kind"].as_str().unwrap_or_default();
        let ids = anchors["ids"].as_array().ok_or(Error::Schema("두 홀 또는 하나의 급전 양단을 선택하세요.").at_field("anchors"))?;
        let sorted = ids.iter().map(|id| identity(id, "anchors.ids")).collect::<Result<BTreeSet<_>>>()?;
        if !matches!((kind, ids.len()), ("holes", 2) | ("feed", 1)) || sorted.len() != ids.len()
        {
            return Err(Error::Schema("두 홀 또는 하나의 급전 양단을 선택하세요.").at_field("anchors"));
        }
        if !pairs.insert((kind, sorted))
        {
            return Err(Error::Conflict("이 기준 쌍에 이미 스마트 치수가 있습니다.").at_field("anchors"));
        }
        if item["mode"] == "reference" && item["target_mm"].is_null()
        {
            continue;
        }
        if item["mode"] != "driving"
        {
            return Err(Error::Schema("참조 또는 구동 치수 모드가 유효하지 않습니다.").at_field("mode"));
        }
        let target = item["target_mm"].as_f64().filter(|value| *value > TOLERANCE && *value <= 1e6)
            .ok_or(Error::Unit("구동 길이 범위를 확인하세요.").at_field("target_mm"))?;
        let [first, second] = smart_points(document, kind, ids).map_err(|_| Error::Conflict("구동 스마트 치수의 기준을 유지해야 합니다.").at_field("anchors"))?;
        let [x, y, z] = std::array::from_fn(|index| second[index] - first[index]);
        if (x.hypot(y).hypot(z) - target).abs() > TOLERANCE
        {
            return Err(Error::Conflict("구동 치수와 충돌합니다. 구동 값을 바꾸거나 참조로 전환하세요.").at_field("target_mm"));
        }
    }
    Ok(())
}

fn smart_points(document: &Value, kind: &str, ids: &[Value]) -> Result<[[f64; 3]; 2]>
{
    if let ("holes", [first, second]) = (kind, ids)
    {
        let hole = |id: &Value| -> Result<[f64; 3]> {
            let fabrication = rows(&document["pcb"]["holes"]).iter().find(|row| row["id"] == *id);
            let row = find(document, "geometry", id).filter(|row| row["kind"] == "via").or(fabrication)
                .filter(|row| !document["board"].is_null() && row["frame_id"] == document["board"]["frame_id"])
                .ok_or(Error::Conflict("기록한 홀이 현재 기판에 없습니다.").at_field("anchors"))?;
            let [x, y] = point(document, &row.get("shape").unwrap_or(row)["center"])?;
            Ok([x, y, 0.0])
        };
        return Ok([hole(first)?, hole(second)?]);
    }
    let port = find(document, "ports", &ids[0]).ok_or(Error::Conflict("급전 양단의 실제 좌표를 먼저 지정하세요.").at_field("anchors"))?;
    let endpoint = |key: &str| -> Result<[f64; 3]> {
        let raw = &port["excitation_box"][key];
        let [x, y] = point(document, raw)?;
        Ok([x, y, number(document, &raw[2], "length")?])
    };
    Ok([endpoint("start")?, endpoint("stop")?])
}

fn find<'a>(document: &'a Value, collection: &str, id: &Value) -> Option<&'a Value>
{
    rows(&document[collection]).iter().find(|row| row["id"] == *id)
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn identity<'a>(value: &'a Value, field: &str) -> Result<&'a str>
{
    value.as_str().filter(|raw| Uuid::parse_str(raw).is_ok_and(|id| id.to_string() == *raw))
        .ok_or_else(|| Error::at_path("E_SCHEMA", "정규 UUID 문자열이 필요합니다.", field))
}

fn number(document: &Value, raw: &Value, dimension: &str) -> Result<f64>
{
    let si = scalar(document, raw, dimension)?.ok_or(Error::Conflict("미정 수량은 보존된 구속을 계산할 수 없습니다.").at_field("constraints"))?;
    let value = if dimension == "length" { si / 0.001 } else { si };
    if !value.is_finite() || dimension == "length" && value.abs() > 1e6
    {
        return Err(Error::Resource("정밀 편집의 좌표/치수 상한 1000000 mm를 초과했습니다.").at_field("constraints"));
    }
    Ok(value)
}

fn point(document: &Value, raw: &Value) -> Result<[f64; 2]>
{
    Ok([number(document, &raw[0], "length")?, number(document, &raw[1], "length")?])
}

fn subtraction(a: [f64; 2], b: [f64; 2]) -> [f64; 2]
{
    [a[0] - b[0], a[1] - b[1]]
}

fn wrapped(angle: f64) -> f64
{
    let mut turn = angle % TAU;
    if turn.abs() > PI || turn.abs() == PI && (angle/TAU).trunc() % 2.0 != 0.0
    {
        turn -= TAU.copysign(turn);
    }
    turn
}
