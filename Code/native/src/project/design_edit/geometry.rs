//! @brief 일반 도체 편집의 종류, 기하 수량과 소유 참조를 확인한다.

use super::{NumericRule, missing_reference, point, require_fields, rows, scalar, uuid};
use crate::{Error, Result};
use geo::{Area, BoundingRect, Contains, Coord, Distance, Euclidean, LineString, Point, Polygon, Validation};
use serde_json::Value;
use std::collections::BTreeSet;

const COMMON: &[&str] = &["id", "kind", "role", "frame_id", "layer_id", "net_id", "material_ref", "include_in_em", "include_in_export", "source_ref"];

pub(in crate::project) fn validate(document: &Value, row: &mut Value, path: &str) -> Result<()>
{
    if document["board"].is_null()
    {
        return Err(Error::Schema("적층, 패턴과 포트를 저장하려면 기판이 필요합니다.").at_field("board"));
    }
    let kind = row["kind"].as_str().unwrap_or_default().to_owned();
    let keys: &[&str] = match kind.as_str()
    {
        "line_path" => &["start", "end", "width"],
        "arc_path" => &["center", "radius", "start_angle", "sweep_angle", "width"],
        "planar_region" => &["outer", "holes"],
        "pad" => &["pad_shape", "center", "size", "rotation"],
        "via" => &["center", "end_layer_id", "finished_hole_diameter", "plating_thickness", "tool_hole_diameter", "fill", "pad_ids"],
        _ => return Err(Error::at_path("E_UNSUPPORTED", "지원하지 않는 도체 의미 모델입니다.", &format!("{path}.kind"))),
    };
    let fields: Vec<_> = COMMON.iter().chain(keys).copied().collect();
    require_fields(row, &fields, &["name"], path)?;
    if let Some(name) = row.get("name")
    {
        if name.as_str().is_none_or(|name| name.trim() != name || name.chars().any(char::is_control))
        {
            return Err(Error::at_path("E_SCHEMA", "이름은 앞뒤 공백과 제어 문자가 없는 1~256자여야 합니다.", &format!("{path}.name")));
        }
    }
    if !matches!(row["role"].as_str(), Some("radiator" | "ground" | "feed" | "short" | "conductor"))
    {
        return Err(Error::at_path("E_UNSUPPORTED", "지원하지 않는 패턴 역할입니다.", &format!("{path}.role")));
    }
    let frame = uuid(&row["frame_id"], &format!("{path}.frame_id"))?.to_string();
    if !document["frames"].as_object().into_iter().flat_map(|frames| frames.values()).any(|item| item["id"] == frame)
    {
        return Err(missing_reference("geometry", row, "frame_id"));
    }
    for (field, collection, optional) in [("layer_id", "stackup", false), ("net_id", "nets", true), ("material_ref", "materials", true)]
    {
        ensure_reference(document, row, path, field, collection, optional)?;
    }
    if let Some(source) = row.get("source_ref").filter(|value| !value.is_null())
        && source.as_str().is_none_or(|text| text.trim().is_empty() || text.chars().count() > 1024 || text.contains('\0'))
    {
        return Err(Error::at_path("E_SCHEMA", "설계 문자열이 유효하지 않습니다.", &format!("{path}.source_ref")));
    }
    for field in ["include_in_em", "include_in_export"]
    {
        if !row[field].is_boolean()
        {
            return Err(Error::at_path("E_SCHEMA", "포함 여부는 명시적 bool이어야 합니다.", &format!("{path}.{field}")));
        }
    }
    match kind.as_str()
    {
        "line_path" =>
        {
            scalar(document, &mut row["width"], "length", &format!("{path}.width"), NumericRule::Positive)?;
            let start = point(document, &mut row["start"], &format!("{path}.start"))?;
            let end = point(document, &mut row["end"], &format!("{path}.end"))?;
            if start.is_some() && start == end
            {
                return Err(Error::at_path("E_GEOMETRY", "선 패턴의 길이는 0보다 커야 합니다.", path));
            }
        }
        "arc_path" =>
        {
            point(document, &mut row["center"], &format!("{path}.center"))?;
            let width = scalar(document, &mut row["width"], "length", &format!("{path}.width"), NumericRule::Positive)?;
            let radius = scalar(document, &mut row["radius"], "length", &format!("{path}.radius"), NumericRule::Positive)?;
            scalar(document, &mut row["start_angle"], "angle", &format!("{path}.start_angle"), NumericRule::Any)?;
            let sweep = scalar(document, &mut row["sweep_angle"], "angle", &format!("{path}.sweep_angle"), NumericRule::Any)?;
            if sweep.is_some_and(|value| value == 0.0 || value.abs() > std::f64::consts::TAU)
            {
                return Err(Error::at_path("E_GEOMETRY", "원호 sweep은 0이 아니고 한 바퀴 이하여야 합니다.", &format!("{path}.sweep_angle")));
            }
            if width.zip(radius).is_some_and(|(width,radius)| width >= 2.0*radius)
            {
                return Err(Error::at_path("E_GEOMETRY", "원호 선폭이 내부 반지름을 없애거나 뒤집습니다.", &format!("{path}.width")));
            }
        }
        "planar_region" => polygon(document, row, path)?,
        "pad" => pad(document, row, path)?,
        "via" => via(document, row, path)?,
        _ => unreachable!("검증 가능한 도체 종류만 여기까지 도달합니다."),
    }
    Ok(())
}

fn polygon(document: &Value, row: &mut Value, path: &str) -> Result<()>
{
    let holes = row["holes"].as_array().filter(|holes| holes.len() <= 8).ok_or_else(||
        Error::at_path("E_GEOMETRY", "다각형 외곽과 최대 8개의 구멍 목록이 필요합니다.", path))?;
    let total = holes.iter().map(|ring| rows(ring).len()).sum::<usize>() + rows(&row["outer"]).len();
    if total > 64
    {
        return Err(Error::at_path("E_GEOMETRY", "각 loop는 3점 이상, 전체는 최대 64점이어야 합니다.", path));
    }
    let outer = ring(document, &mut row["outer"], &format!("{path}.loop[0]"), path)?;
    let holes = row["holes"].as_array_mut().expect("검증된 구멍 목록");
    let mut interior = Vec::new();
    for (index, hole) in holes.iter_mut().enumerate()
    {
        interior.push(ring(document, hole, &format!("{path}.loop[{}]", index + 1), path)?);
    }
    if let Some((outer, interior)) = outer.zip(interior.into_iter().collect::<Option<Vec<_>>>())
    {
        validate_region(&Polygon::new(LineString::new(outer), interior.into_iter().map(LineString::new).collect()), path)?;
    }
    Ok(())
}

fn ring(document: &Value, raw: &mut Value, path: &str, region: &str) -> Result<Option<Vec<Coord>>>
{
    let points = raw.as_array_mut().filter(|points| points.len() >= 3).ok_or_else(||
        Error::at_path("E_GEOMETRY", "각 loop는 3점 이상, 전체는 최대 64점이어야 합니다.", region))?;
    Ok(points.iter_mut().enumerate().map(|(i, value)| point(document, value, &format!("{path}[{i}]")))
        .collect::<Result<Vec<_>>>()?.into_iter().collect::<Option<Vec<_>>>())
}

/// @brief 구멍은 외곽 안에 있어야 하며 좌표 범위에 맞는 공차로 모든 경계 접촉을 확인한다.
pub(in crate::project) fn validate_region(region: &Polygon, path: &str) -> Result<()>
{
    let rings = std::iter::once(region.exterior()).chain(region.interiors()).collect::<Vec<_>>();
    let bounds = region.bounding_rect().ok_or(Error::Integrity("다각형 외곽과 구멍의 좌표가 비었습니다."))?;
    let span = bounds.width().max(bounds.height());
    let max_ulp = rings.iter().flat_map(|ring| &ring.0).flat_map(|point| [point.x, point.y])
        .map(super::stack::ulp).fold(0.0, f64::max);
    let tolerance = (span * 1e-12).max(max_ulp * 8.0);
    if !span.is_finite() || span <= tolerance
    {
        return Err(Error::at_path("E_GEOMETRY", "다각형의 크기를 표현할 수 없습니다.", path));
    }
    let outer = Polygon::new(region.exterior().clone(), Vec::new());
    for (index, ring) in rings.iter().enumerate()
    {
        let field = if index == 0 { format!("{path}.outer") } else { format!("{path}.holes[{}]", index - 1) };
        let edges = ring.lines().collect::<Vec<_>>();
        if Polygon::new((*ring).clone(), Vec::new()).unsigned_area() <= tolerance * span
            || edges.iter().any(|line| Euclidean.distance(Point::from(line.start), Point::from(line.end)) <= tolerance)
        {
            return Err(Error::at_path("E_GEOMETRY", "다각형의 반복점, 0 길이 변 또는 퇴화 면적은 허용하지 않습니다.", &field));
        }
        for (start, left) in edges.iter().enumerate()
        {
            if edges.iter().enumerate().skip(start + 2).any(|(end, right)|
                (start != 0 || end != edges.len() - 1) && Euclidean.distance(left, right) <= tolerance)
            {
                return Err(Error::at_path("E_GEOMETRY", "다각형 경계가 자기 교차하거나 접합니다.", &field));
            }
        }
        if index > 0 && !outer.contains(&Point::from(ring.0[0]))
        {
            return Err(Error::at_path("E_GEOMETRY", "구멍은 외곽의 엄격한 내부에 있어야 합니다.", &field));
        }
        if rings[..index].iter().any(|previous| Euclidean.distance(*ring, *previous) <= tolerance)
        {
            return Err(Error::at_path("E_GEOMETRY", "구멍 경계가 외곽 또는 다른 구멍과 접하거나 교차합니다.", path));
        }
    }
    if !region.is_valid()
    {
        return Err(Error::at_path("E_GEOMETRY", "다각형의 외곽과 구멍의 위치를 확인하십시오.", path));
    }
    Ok(())
}

fn pad(document: &Value, row: &mut Value, path: &str) -> Result<()>
{
    if !matches!(row["pad_shape"].as_str(), Some("circle" | "rectangle"))
    {
        return Err(Error::at_path("E_UNSUPPORTED", "초기 패드는 원형과 직사각형을 지원합니다.", &format!("{path}.pad_shape")));
    }
    point(document, &mut row["center"], &format!("{path}.center"))?;
    let key = format!("{path}.size");
    let Some([x,y]) = row["size"].as_array_mut().map(Vec::as_mut_slice) else
    {
        return Err(Error::at_path("E_SCHEMA", "평면 좌표에는 길이 수량 두 개가 필요합니다.", &key));
    };
    let size = [scalar(document,x,"length",&format!("{key}[0]"),NumericRule::Any)?,
        scalar(document,y,"length",&format!("{key}[1]"),NumericRule::Any)?];
    if size.iter().flatten().any(|value| *value <= 0.0)
    {
        return Err(Error::at_path("E_GEOMETRY", "패드 치수는 양수여야 합니다.", &key));
    }
    if row["pad_shape"] == "circle" && let [Some(first),Some(second)] = size
        && (first-second).abs() > first.abs().max(second.abs())*1e-12
    {
        return Err(Error::at_path("E_GEOMETRY", "원형 패드의 두 치수는 같은 지름이어야 합니다.", &key));
    }
    scalar(document, &mut row["rotation"], "angle", &format!("{path}.rotation"), NumericRule::Any)?;
    Ok(())
}

fn via(document: &Value, row: &mut Value, path: &str) -> Result<()>
{
    point(document, &mut row["center"], &format!("{path}.center"))?;
    ensure_reference(document, row, path, "end_layer_id", "stackup", false)?;
    for field in ["finished_hole_diameter", "plating_thickness", "tool_hole_diameter"]
    {
        scalar(document, &mut row[field], "length", &format!("{path}.{field}"), NumericRule::Positive)?;
    }
    if row["fill"] != "none"
    {
        return Err(Error::at_path("E_UNSUPPORTED", "초기 비아는 충진하지 않은 도금 관통 구멍을 지원합니다.", &format!("{path}.fill")));
    }
    let field = format!("{path}.pad_ids");
    let mut used = BTreeSet::new();
    let valid = row["pad_ids"].as_array().is_some_and(|ids| ids.len() <= 8 &&
        ids.iter().all(|id| id.as_str().is_some_and(|id| used.insert(id))));
    if !valid
    {
        return Err(Error::at_path("E_SCHEMA", "비아 패드는 중복 없는 최대 8개의 참조여야 합니다.", &field));
    }
    for reference in rows(&row["pad_ids"])
    {
        let id = uuid(reference, &field)?.to_string();
        let pad = rows(&document["geometry"]).iter().find(|row| row["id"] == id)
            .ok_or_else(|| missing_reference("geometry", row, "pad_ids"))?;
        if pad["kind"] != "pad"
        {
            return Err(Error::at_path("E_GEOMETRY", "비아 패드 참조는 pad 형상이어야 합니다.", &field));
        }
    }
    Ok(())
}

fn ensure_reference(document: &Value, row: &Value, path: &str, field: &str, collection: &str, optional: bool) -> Result<()>
{
    if optional && row[field].is_null()
    {
        return Ok(());
    }
    let id = uuid(&row[field], &format!("{path}.{field}"))?.to_string();
    if !rows(&document[collection]).iter().any(|entry| entry["id"] == id)
    {
        return Err(missing_reference("geometry", row, field));
    }
    Ok(())
}

pub(in crate::project) fn references(document: &Value, id: &str) -> Result<()>
{
    for port in rows(&document["ports"])
    {
        for field in ["positive_geometry_id", "reference_geometry_id"]
        {
            if port[field] == id
            {
                return Err(missing_reference("ports", port, field));
            }
        }
    }
    for via in rows(&document["geometry"])
    {
        if rows(&via["pad_ids"]).iter().any(|pad| pad == id)
        {
            return Err(missing_reference("geometry", via, "pad_ids"));
        }
    }
    if let Some(index) = rows(&document["connections"]).iter().position(|entry| rows(&entry["object_ids"]).iter().any(|item| item == id))
    {
        return Err(Error::at_path("E_CONFLICT", "기대 연결이 없는 도체를 참조합니다.", &format!("connections[{index}].object_ids")));
    }
    Ok(())
}
