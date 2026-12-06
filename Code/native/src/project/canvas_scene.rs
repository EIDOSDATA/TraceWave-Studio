//! @brief 원본 개정과 파생 설계를 공통 밀리미터 평면 표시 형식으로 읽는다.

use super::*;
use crate::project::network_import::quantity::unit_scale;

pub(super) const MAX_CANVAS_BYTES: usize = 60 * 1024;
const MAX_COORDINATE: f64 = 1e9;
const MIN_LINE: f64 = 1e-9;
const MIN_SWEEP: f64 = 1e-10;

impl Project
{
    /// @brief 표시 가능한 개정의 공통 평면 도형과 표시 제약을 읽는다.
    pub fn design_scene(&self, revision: Uuid) -> Result<Value>
    {
        let document = self.read_revision(revision)?;
        let mut view = canvas_scene(&document)?;
        let board_frame = &document["frames"]["board"]["id"];
        let foreign: BTreeSet<_> = rows(&document["geometry"])?.iter()
            .filter(|row| &row["frame_id"] != board_frame).filter_map(|row| row["id"].as_str()).collect();
        view["shapes"].as_array_mut().expect("평면 투영의 도형 목록")
            .retain(|shape| !shape["id"].as_str().is_some_and(|id| foreign.contains(id)));
        let omissions = view["omissions"].as_array_mut().expect("평면 투영의 생략 항목 목록");
        omissions.extend(foreign.into_iter().map(|id| json!({"id":id,"message":"기판과 다른 좌표계에 속한 도형은 이 평면에 표시하지 않았습니다."})));
        if document["board"]["cutouts"].as_array().is_some_and(|rows| !rows.is_empty())
        {
            omissions.push(json!({"id":document["board"]["id"],"message":"기판의 내부 가공 구멍은 평면 도형에 표시하지 않았습니다."}));
        }
        if document["pcb"].as_object().is_some_and(|parts| parts.values().any(|part| part.as_array().is_some_and(|rows| !rows.is_empty())))
        {
            omissions.push(json!({"id":document["board"]["id"],"message":"PCB 전용 가공 및 소유 관계는 별도의 원문에 보존했습니다."}));
        }
        Ok(view)
    }
}

/// @brief 공개 후보 검토의 기존 응답 크기 이내에서 평면 투영을 반환한다.
pub(super) fn candidate_canvas_scene(document: &Value) -> Result<Value>
{
    let view = canvas_scene(document)?;
    if canonical_bytes(&view)?.len() > MAX_CANVAS_BYTES
    {
        return Err(Error::Resource("2D 표시 DTO가 해당 전송 크기 상한을 초과했습니다."));
    }
    Ok(view)
}

pub(super) fn canvas_scene(document: &Value) -> Result<Value>
{
    let mut omissions = Vec::new();
    let displayed = displayed_board(document, &mut omissions);
    let layers = rows(&document["stackup"])?;
    let geometry = rows(&document["geometry"])?;
    let labels = labels(geometry)?;
    let mut shapes = Vec::new();
    for row in geometry
    {
        let id = row["id"].as_str().unwrap_or_default();
        let label = labels.get(id).map_or("", String::as_str);
        match shape(document,row,layers,label,&mut omissions)
        {
            Ok(shape) => shapes.push(shape),
            Err(reason) => omissions.push(json!({"id":row["id"],"message":reason})),
        }
    }
    let ports = rows(&document["ports"])?;
    let mut result = json!({"profile":CANVAS_PROFILE,"project_id":document["project_id"],"revision_id":document["revision_id"],
        "unit":"mm","angle_unit":"deg","ranges":{"max_coordinate_mm":MAX_COORDINATE,
            "min_line_length_mm":MIN_LINE,"min_abs_sweep_deg":MIN_SWEEP},"board":displayed,"shapes":shapes,"omissions":omissions,
        "layers":layers.iter().map(|layer| json!({"id":layer["id"],"label":layer["name"],"role":layer["role"]})).collect::<Vec<_>>()});
    if !ports.is_empty()
    {
        let projected: Vec<_> = ports.iter().map(|port| port_marker(document,port)).collect();
        result["port_marker"] = projected[0].clone();
        if projected.len() > 1
        {
            result["port_markers"] = json!(projected);
        }
    }
    Ok(result)
}

/// @brief 기판 외곽의 같은 단위와 범위를 2D 표시와 평면 계산에 사용한다.
pub(super) fn displayed_board(document: &Value, omissions: &mut Vec<Value>) -> Value
{
    let board = &document["board"];
    if board.is_null()
    {
        Value::Null
    }
    else
    {
        let outline = &board["outline"];
        let mut displayed = json!({"id":board["id"]});
        apply_name(&mut displayed,board,board["name"].as_str().unwrap_or("기판 01"));
        let kind = outline["kind"].as_str().unwrap_or("rectangle");
        if matches!(kind,"circle" | "polygon")
        {
            displayed["kind"] = json!(kind);
        }
        let board_fields: &[&str] = match kind
        {
            "circle" => &["center","radius"],
            "polygon" => &["outer"],
            _ => &["width","height"],
        };
        for key in board_fields
        {
            let path = format!("board.outline.{key}");
            displayed[*key] = match *key
            {
                "center" => displayed_point(document, &outline[*key], &path).map(|values| json!(values)),
                "outer" => displayed_loop(document, &outline[*key], &path, false).map(|values| json!(values)),
                _ => displayed_quantity(document, &outline[*key], "length", "mm", &path).map(|value| json!(value)),
            }.unwrap_or_else(|reason| {
                omissions.push(json!({"id":board["id"],"message":reason}));
                Value::Null
            });
        }
        if kind == "circle" && let Some(radius) = displayed["radius"].as_f64()
            && displayed["center"].as_array().is_some_and(|coordinates| coordinates.iter().any(|value| {
                value.as_f64().is_some_and(|center| center.abs()+radius > MAX_COORDINATE || center-radius >= center+radius)
            }))
        {
            displayed["radius"] = Value::Null;
            omissions.push(json!({"id":board["id"],"message":"원형 기판 외곽이 2D 좌표 범위 또는 표현 정밀도를 벗어났습니다."}));
        }
        displayed
    }
}

/// @brief 한 원본 도체의 2D 수량을 도면과 평면 연산이 공유한다.
pub(super) fn projected_shape(document: &Value, source: &Value) -> Result<Value>
{
    let layers = rows(&document["stackup"])?;
    let id = source["id"].as_str().ok_or(Error::Schema("도형의 식별자가 없습니다."))?;
    shape(document, source, layers, "", &mut Vec::new())
        .map_err(|reason| Error::Diagnostic {code: "E_GEOMETRY", message: "구리면 계산에 쓸 도체 치수를 확인하십시오.",
            details: json!({"field_path": format!("geometry.{id}"), "reason": reason})})
}

fn shape(document: &Value, source: &Value, layers: &[Value], label: &str, omissions: &mut Vec<Value>)
    -> std::result::Result<Value, String>
{
    let kind = source["kind"].as_str().ok_or("도형 종류가 없습니다.")?;
    let id = source["id"].as_str().ok_or("도형의 식별자가 없습니다.")?;
    let prefix = format!("geometry.{id}");
    let mut row = json!({"id":id,"kind":kind,"layer_id":source["layer_id"],"role":source["role"]});
    apply_name(&mut row,source,label);
    let scalar = |key: &str| displayed_quantity(document, &source[key], "length", "mm", &format!("{prefix}.{key}"));
    let degrees = |key: &str| displayed_quantity(document, &source[key], "angle", "deg", &format!("{prefix}.{key}"));
    let point_at = |key: &str| displayed_point(document, &source[key], &format!("{prefix}.{key}"));
    let direct = |value: &Value| value.get("parameter_id").is_none() && value["value_si"].as_f64().is_some();
    let point_is_literal = |value: &Value| value.as_array().is_some_and(|points| points.iter().all(direct));
    if matches!(kind, "line_path" | "arc_path")
    {
        row["width"] = json!(scalar("width")?);
    }
    match kind
    {
        "planar_region" =>
        {
            row["outer"] = json!(displayed_loop(document, &source["outer"], &format!("{prefix}.outer"), true)?);
            let holes = rows(&source["holes"]).map_err(|error| message(&error))?;
            row["holes"] = json!(holes.iter().enumerate().map(|(index, hole)|
                displayed_loop(document, hole, &format!("{prefix}.holes.{index}"), true)).collect::<std::result::Result<Vec<_>, _>>()?);
            row["movable"] = json!(rows(&source["outer"]).map_err(|error| message(&error))?.iter()
                .chain(holes.iter().flat_map(|hole| hole.as_array().into_iter().flatten()))
                .all(point_is_literal));
        }
        "line_path" =>
        {
            let a = point_at("start")?;
            let b = point_at("end")?;
            let left = point_is_literal(&source["start"]);
            let right = point_is_literal(&source["end"]);
            if (b[0]-a[0]).hypot(b[1]-a[1]) <= MIN_LINE
            {
                return Err(format!("2D 표시 profile의 선 길이 하한 이하입니다: {prefix}"));
            }
            row["start"] = json!(a);
            row["end"] = json!(b);
            row["movable"] = json!(left && right);
            row["endpoint_mask"] = json!(u8::from(left) | (u8::from(right)<<1));
        }
        "pad" | "via" | "arc_path" =>
        {
            row["center"] = json!(point_at("center")?);
            row["movable"] = json!(point_is_literal(&source["center"]));
            if kind == "pad"
            {
                row["pad_shape"] = source["pad_shape"].clone();
                row["size"] = json!(point_at("size")?);
                row["rotation"] = json!(degrees("rotation")?);
            }
            else if kind == "arc_path"
            {
                row["radius"] = json!(scalar("radius")?);
                row["start_angle"] = json!(degrees("start_angle")?);
                let angle = degrees("sweep_angle")?;
                if angle.abs() <= MIN_SWEEP
                {
                    return Err(format!("2D 표시 profile의 원호 회전량 하한 이하입니다: {prefix}.sweep_angle"));
                }
                row["sweep_angle"] = json!(angle);
                row["endpoint_mask"] = json!(if direct(&source["sweep_angle"]) {2 + u8::from(direct(&source["start_angle"]))} else {0});
            }
            else
            {
                let order = |key: &str| layers.iter().find(|layer| layer["id"] == source[key]).and_then(|layer| layer["order"].as_u64())
                    .ok_or("비아의 적층 참조가 다릅니다.");
                let span = order("layer_id")?..=order("end_layer_id")?;
                row["span_layer_ids"] = json!(layers.iter().filter(|layer| layer["role"] == "conductor"
                    && layer["order"].as_u64().is_some_and(|order| span.contains(&order))).map(|layer| &layer["id"]).collect::<Vec<_>>());
                for key in ["finished_hole_diameter","plating_thickness","tool_hole_diameter"]
                {
                    row[key] = match scalar(key)
                    {
                        Ok(length) => json!(length),
                        Err(reason) =>
                        {
                            omissions.push(json!({"id":id,"message":reason}));
                            Value::Null
                        }
                    };
                }
            }
        }
        _ => return Err("지원하지 않는 2D 도형입니다.".to_owned()),
    }
    Ok(row)
}

pub(super) fn port_marker(document: &Value, port: &Value) -> Value
{
    let mut marker = json!({"id":port["id"],"terminal_ids":[port["positive_geometry_id"],port["reference_geometry_id"]],
        "point_mm":null,"reason":"급전 시작/끝 좌표가 미정입니다."});
    let excitation = &port["excitation_box"];
    if !excitation.is_null()
    {
        let projected = (|| Ok::<_, String>((displayed_point(document, &excitation["start"], "excitation_box.start")?,
            displayed_point(document, &excitation["stop"], "excitation_box.stop")?)))();
        match projected
        {
            Ok((a,b)) =>
            {
                marker["point_mm"] = json!([(a[0]+b[0])/2.,(a[1]+b[1])/2.]);
                marker["reason"] = json!("");
            }
            Err(reason) => marker["reason"] = json!(reason),
        }
    }
    marker
}

fn apply_name(row: &mut Value, source: &Value, label: &str)
{
    row["name"] = source["name"].clone();
    row["name_state"] = json!(if source.get("name").is_some() {"stored"} else {"temporary"});
    row["label"] = json!(label);
}

pub(crate) fn labels(geometry: &[Value]) -> Result<BTreeMap<String,String>>
{
    let mut numbered = BTreeMap::<&str,String>::new();
    let stored: Vec<_> = geometry.iter().filter_map(|row| row["name"].as_str()).collect();
    let mut rows: Vec<_> = geometry.iter().collect();
    rows.sort_by_key(|row| row["id"].as_str());
    rows.into_iter().map(|row| {
        let id = row["id"].as_str().ok_or(Error::Schema("도형의 UUID가 없습니다."))?;
        if let Some(name) = row["name"].as_str()
        {
            return Ok((id.to_owned(),name.to_owned()));
        }
        let prefix = shape_name_prefix(row);
        let next = numbered.entry(prefix).or_insert_with(|| next_number(prefix, stored.iter().copied()));
        let name = format!("{prefix} {next:0>2}");
        increment_number(next);
        Ok((id.to_owned(),name))
    }).collect()
}

/// @brief 기존 이름의 정확한 숫자 접미어 뒤에 첫 후보를 표시한다.
pub(super) fn numbered_name<'a>(prefix: &str, names: impl Iterator<Item = &'a str>) -> String
{
    format!("{prefix} {:0>2}", next_number(prefix, names))
}

fn next_number<'a>(prefix: &str, names: impl Iterator<Item = &'a str>) -> String
{
    let maximum = names.filter_map(|name| name.strip_prefix(prefix)?.strip_prefix(' '))
        .filter(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
        .map(|digits| digits.trim_start_matches('0'))
        .max_by(|first, second| first.len().cmp(&second.len()).then_with(|| first.cmp(second)))
        .unwrap_or("0");
    let mut number = maximum.to_owned();
    increment_number(&mut number);
    number
}

fn increment_number(number: &mut String)
{
    let mut digits = number.as_bytes().to_vec();
    for digit in digits.iter_mut().rev()
    {
        if *digit != b'9'
        {
            *digit += 1;
            *number = String::from_utf8(digits).expect("십진 숫자만 필요합니다.");
            return;
        }
        *digit = b'0';
    }
    number.clear();
    number.push('1');
    number.extend(digits.into_iter().map(char::from));
}

/// @brief 저장 이름과 읽기 전용 후보가 도체 역할의 같은 이름 접두어를 사용한다.
pub(super) fn shape_name_prefix(row: &Value) -> &'static str
{
    match (row["kind"].as_str(),row["role"].as_str())
    {
        (Some("line_path"),Some("feed")) => "급전선",
        (Some("line_path"),_) => "선",
        (Some("arc_path"),_) => "원호",
        (Some("planar_region"),Some("ground")) => "접지면",
        (Some("planar_region"),_) => "면",
        (Some("pad"),_) => "패드",
        (Some("via"),_) => "비아",
        _ => "객체",
    }
}

fn rows(value: &Value) -> Result<&[Value]>
{
    value.as_array().map(Vec::as_slice).ok_or(Error::Schema("2D 표시 원문의 목록이 다릅니다."))
}

/// @brief 표시하지 못한 길이·좌표의 원래 필드 경로와 상태를 보존한다.
fn displayed_quantity(document: &Value, raw: &Value, dimension: &str, unit: &str, field: &str)
    -> std::result::Result<f64, String>
{
    quantity(document, raw, dimension, unit).map_err(|error| match error
    {
        Error::Geometry("2D 표시 수량이 미정입니다.") =>
        {
            let value = raw["parameter_id"].as_str().map_or(raw, |id| &document["parameters"][id]["quantity"]);
            let status = match value["status"].as_str().unwrap_or("missing")
            {
                "missing" => "미정",
                "not_applicable" => "해당 없음",
                "unsupported" => "미지원",
                other => other,
            };
            format!("치수에 표시할 값이 없습니다 ({status}): {field}")
        }
        Error::Geometry("2D 표시 profile의 좌표/치수 상한을 벗어났습니다.") =>
            format!("2D 표시 profile의 좌표/치수 상한을 벗어났습니다: {field}"),
        _ => message(&error),
    })
}

/// @brief 모든 명시한 좌표를 검토하고 표시 평면의 X와 Y만 반환한다.
fn displayed_point(document: &Value, raw: &Value, field: &str) -> std::result::Result<[f64; 2], String>
{
    let coordinates = rows(raw).map_err(|error| message(&error))?;
    let mut projected = [0.0; 2];
    if coordinates.len() < projected.len()
    {
        return Err("2D 표시 좌표에는 X와 Y가 필요합니다.".to_owned());
    }
    for (index, coordinate) in coordinates.iter().enumerate()
    {
        let value = displayed_quantity(document, coordinate, "length", "mm", &format!("{field}.{index}"))?;
        if let Some(axis) = projected.get_mut(index)
        {
            *axis = value;
        }
    }
    Ok(projected)
}

/// @brief 외곽과 내부 루프의 원래 점 번호를 진단에 포함한다.
fn displayed_loop(document: &Value, raw: &Value, field: &str, indexed: bool)
    -> std::result::Result<Vec<[f64; 2]>, String>
{
    rows(raw).map_err(|error| message(&error))?.iter().enumerate().map(|(index, point)|
    {
        let path = if indexed { format!("{field}.{index}") } else { field.to_owned() };
        displayed_point(document, point, &path)
    }).collect()
}

pub(super) fn point(document: &Value, raw: &Value) -> Result<[f64;2]>
{
    if rows(raw)?.len() < 2
    {
        return Err(Error::Geometry("2D 표시 좌표에는 X와 Y가 필요합니다."));
    }
    Ok([quantity(document,&raw[0],"length","mm")?,quantity(document,&raw[1],"length","mm")?])
}

pub(super) fn quantity(document: &Value, raw: &Value, dimension: &str, unit: &str) -> Result<f64>
{
    let value = raw["parameter_id"].as_str().map_or(raw,|id| &document["parameters"][id]["quantity"]);
    if value["dimension"] != dimension
    {
        return Err(Error::Unit("2D 표시 수량의 물리 차원이 다릅니다."));
    }
    let number = value["value_si"].as_f64().ok_or(Error::Geometry("2D 표시 수량이 미정입니다."))? /
        unit_scale(unit,dimension).expect("등록한 표시 단위");
    if !number.is_finite() || dimension == "length" && number.abs() > MAX_COORDINATE
    {
        return Err(Error::Geometry("2D 표시 profile의 좌표/치수 상한을 벗어났습니다."));
    }
    Ok(number)
}

fn message(error: &Error) -> String
{
    let text = error.to_string();
    text.split_once(' ').map_or(text.as_str(),|(_,reason)| reason).to_owned()
}
