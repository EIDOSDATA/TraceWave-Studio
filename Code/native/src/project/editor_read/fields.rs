//! @brief 선택한 원본의 편집 필드와 표시 단위를 구성한다.

use super::{PCB, PRIMARY, View, rows};
use crate::canonical::catalog_bytes;
use crate::project::network_import::quantity::{UNITS, unit_names, unit_scale};
use crate::{Error, Result};
use serde_json::{Value, json};

impl View<'_>
{
    pub(super) fn fields(&self, kind: &str, id: &str) -> Result<Vec<Value>>
    {
        let document = self.document;
        if kind == "project" && document["project_id"] == id
        {
            return Ok(vec![text("name", "이름", &document["metadata"]["name"]),
                text("description", "설명", &document["metadata"]["description"])]);
        }
        if let Some((_, collection)) = PCB.iter().find(|(name, _)| *name == kind)
        {
            let row = find(self.pcb_rows(collection), id)?;
            let origin = if row["origin"].is_null() { "직접 입력" } else { "보존된 수입 원본 참조" };
            return Ok(vec![read_only("name", "이름", &row["name"]),
                read_only("editing", "편집", "PCB 형상과 제조 입력에서 원자 검토 후 편집하십시오."),
                read_only("source_refs", "출처 기록", joined(rows(&row["source_refs"]))), read_only("origin", "수입 원본", origin)]);
        }
        if kind == "parameter"
        {
            return self.parameter_fields(document["parameters"].get(id).ok_or_else(missing_selection)?);
        }
        if matches!(kind, "new_parameter" | "new_material" | "new_net" | "new_port")
        {
            return self.new_fields(kind, id);
        }
        let (collection, obj) = if kind == "board" && document["board"]["id"] == id
        {
            ("board", &document["board"])
        }
        else
        {
            let (_, collection) = PRIMARY.iter().find(|(name, _)| *name == kind).ok_or_else(missing_selection)?;
            (*collection, find(rows(&document[*collection]), id)?)
        };
        let mut fields = Vec::new();
        if matches!(kind, "board" | "geometry") && obj.get("name").is_none()
        {
            let mut field = text("name", "이름", "");
            field["help"] = json!(format!("이름을 지정하기 전까지 표시하는 임시 이름: {}. 이름을 입력하고 적용하면 저장됩니다.",
                self.label(collection, obj)));
            fields.push(field);
        }
        let surface = FieldView { view: self, kind };
        surface.walk(obj, "", "", &mut fields)?;
        if kind == "port" && obj.get("excitation_box").is_none()
        {
            surface.walk(&empty_box(), "excitation_box", "급전 영역", &mut fields)?;
        }
        Ok(fields)
    }

    /// @brief 새 객체는 원본에 쓰지 않고 기본 표시와 식별자 충돌만 검사한다.
    fn new_fields(&self, kind: &str, id: &str) -> Result<Vec<Value>>
    {
        let values = self.new_record_parts(kind, id)?;
        if kind == "new_parameter"
        {
            return self.parameter_fields(&Value::Object(values.into_iter().map(|(key, value)| (key.to_owned(), value)).collect()));
        }
        let surface = FieldView { view: self, kind };
        let mut fields = Vec::new();
        for (name, value) in values
        {
            if name == "validity_hz"
            {
                for limit in ["min", "max"]
                {
                    surface.walk(&value[limit], &format!("validity_hz.{limit}"),
                        &format!("유효 주파수 / {}", field_label(limit)), &mut fields)?;
                }
            }
            else
            {
                surface.walk(&value, name, field_label(name), &mut fields)?;
            }
        }
        Ok(fields)
    }

    /// @brief 새 객체의 저장 후보와 조회 폼이 같은 초기값을 사용한다.
    pub(super) fn new_record_parts(&self, kind: &str, id: &str) -> Result<Vec<(&'static str, Value)>>
    {
        let document = self.document;
        if document["project_id"] == id || document["revision_id"] == id || document["board"]["id"] == id
            || rows(&document["parent_revision_ids"]).iter().any(|value| value == id) || document["parameters"].get(id).is_some()
            || document["frames"].as_object().into_iter().flat_map(|frames| frames.values()).any(|frame| frame["id"] == id)
            || PRIMARY.iter().any(|(_, collection)| rows(&document[*collection]).iter().any(|row| row["id"] == id))
        {
            return Err(Error::Conflict("새 식별자가 기존 객체와 충돌합니다.").at_field("selection.id"));
        }
        let frequency = || json!({"min": missing("frequency", "GHz"), "max": missing("frequency", "GHz")});
        let values = match kind
        {
            "new_parameter" => vec![("id", json!(id)), ("name", json!("")), ("quantity", missing("length", "mm"))],
            "new_net" => vec![("id", json!(id)), ("name", json!(""))],
            "new_material" => vec![("id", json!(id)), ("name", json!("")), ("model", json!("isotropic_constant")),
                ("epsilon_r", missing("dimensionless", "1")), ("tan_delta", missing("dimensionless", "1")),
                ("conductivity", missing("conductivity", "S/m")), ("validity_hz", frequency()),
                ("source_refs", json!([])), ("assumptions", json!([]))],
            _ =>
            {
                if document["board"].is_null() || rows(&document["geometry"]).len() < 2
                {
                    return Err(Error::Port("포트를 생성하려면 기판과 서로 다른 도체 패턴 두 개가 필요합니다.").at_field("ports"));
                }
                let ports = rows(&document["ports"]);
                if ports.len() >= 12
                {
                    return Err(Error::Port("현재 사용할 수 있는 12개 급전을 모두 지정했습니다.").at_field("ports"));
                }
                let name = super::canvas_scene::numbered_name("급전", ports.iter().filter_map(|port| port["name"].as_str()));
                if name.chars().count() > 256
                {
                    return Err(Error::Schema("이름은 앞뒤 공백과 제어 문자가 없는 1~256자여야 합니다.").at_field("name"));
                }
                vec![("id", json!(id)), ("name", json!(name)), ("kind", json!("lumped")), ("positive_geometry_id", json!("")),
                    ("reference_geometry_id", json!("")), ("resistance", missing("impedance", "ohm")),
                    ("reference_plane", json!("집중 포트의 급전 영역")), ("polarity", json!(1)), ("direction", json!([1.0, 0.0, 0.0])),
                    ("validity_hz", frequency()), ("excitation_box", empty_box())]
            }
        };
        Ok(values)
    }

    fn parameter_fields(&self, obj: &Value) -> Result<Vec<Value>>
    {
        let quantity = &obj["quantity"];
        let (value, unit, note) = display_quantity(quantity, None)?;
        let expression = &obj["expression"];
        let mode = if expression.is_object() { "expression" } else { quantity_mode(quantity, "") };
        let dimension = quantity["dimension"].as_str().ok_or(Error::Unit("저장한 수량의 물리 차원이 없습니다."))?;
        let mut dimensions = Vec::new();
        for (_, dimension, _) in UNITS
        {
            if !dimensions.contains(dimension)
            {
                dimensions.push(*dimension);
            }
        }
        Ok(vec![
            text("name", "이름", &obj["name"]),
            choose("mode", "입력 방식", mode, vec![choice("value", "직접 입력"), choice("missing", "미정"), choice("expression", "표현식")]),
            text("value", "값", value), choose("unit", "표시 단위", unit, UNITS.iter().map(|(unit, _, _)| labelled_choice(unit)).collect()),
            choose("dimension", "물리 차원", dimension, dimensions.into_iter().map(labelled_choice).collect()),
            text("expression", "표현식", expression["text"].as_str().unwrap_or("")),
            field("bindings", "변수 결합", if expression.is_null() { json!({}) } else { expression["bindings"].clone() },
                "bindings", self.parameter_choices(None), false),
            read_only("status", "입력 상태", &quantity["status"]), read_only("display_note", "표시 안내", note),
        ])
    }
}

struct FieldView<'a, 'b>
{
    view: &'a View<'b>,
    kind: &'a str,
}

impl FieldView<'_, '_>
{
    /// @brief 선택 객체의 원래 경로에서 중첩 필드와 읽기 전용 값을 표시한다.
    fn walk(&self, value: &Value, key: &str, label: &str, fields: &mut Vec<Value>) -> Result<()>
    {
        let name = key.rsplit('.').next().unwrap_or(key);
        match value
        {
            Value::Object(values) if values.contains_key("value_si") || (values.len() == 1 && values.contains_key("parameter_id")) =>
                self.quantity_fields(value, key, label, fields)?,
            Value::Object(values) =>
            {
                for (name, value) in values
                {
                    let path = if key.is_empty() { name.clone() } else { format!("{key}.{name}") };
                    let caption = if label.is_empty() { field_label(name).to_owned() } else { format!("{label} / {}", field_label(name)) };
                    self.walk(value, &path, &caption, fields)?;
                }
            }
            Value::Array(items) => self.array_fields(items, name, key, label, fields)?,
            _ => fields.push(self.scalar_field(value, name, key, label)?),
        }
        Ok(())
    }

    fn quantity_fields(&self, raw: &Value, key: &str, label: &str, fields: &mut Vec<Value>) -> Result<()>
    {
        let (quantity, id) = self.view.quantity(raw)?;
        let dimension = quantity["dimension"].as_str().ok_or(Error::Unit("저장한 수량의 물리 차원이 없습니다."))?;
        let (number, unit, note) = display_quantity(quantity, None)?;
        let mut references = vec![choice("", "선택 없음")];
        references.extend(self.view.parameter_choices(Some(dimension)));
        fields.extend([
            choose(&format!("{key}.mode"), &format!("{label} 입력 방식"), quantity_mode(quantity, id),
                vec![choice("value", "직접 입력"), choice("missing", "미정"), choice("parameter", "매개변수 참조")]),
            text(&format!("{key}.value"), &format!("{label} 값"), number),
            choose(&format!("{key}.unit"), &format!("{label} 단위"), unit, unit_names(dimension).into_iter().map(labelled_choice).collect()),
            choose(&format!("{key}.parameter_id"), &format!("{label} 참조"), id, references),
            read_only(&format!("{key}.status"), &format!("{label} 입력 상태"), &quantity["status"]),
            read_only(&format!("{key}.display_note"), &format!("{label} 표시 안내"), note),
        ]);
        Ok(())
    }

    fn array_fields(&self, items: &[Value], name: &str, key: &str, label: &str, fields: &mut Vec<Value>) -> Result<()>
    {
        if self.kind == "board" && key == "cutouts"
        {
            fields.push(read_only(key, "기판 내부 절삭", format!("{}개 (PCB 도구에서 편집)", items.len())));
        }
        else if name == "outer" || key.rsplit('.').nth(1) == Some("holes")
        {
            let table = items.iter().map(|point| {
                rows(point).iter().map(|raw| {
                    let (quantity, id) = self.view.quantity(raw)?;
                    let (value, unit, _) = display_quantity(quantity, Some("mm"))?;
                    Ok(json!({"mode": quantity_mode(quantity, id), "value": value, "parameter_id": id, "unit": unit}))
                }).collect::<Result<Vec<_>>>()
            }).collect::<Result<Vec<_>>>()?;
            fields.push(field(key, label, json!(table), "coordinate_table", Vec::new(), false));
        }
        else if matches!(name, "source_refs" | "assumptions")
        {
            fields.push(read_only(key, label, joined(items)));
        }
        else if name == "pad_ids"
        {
            let document = self.view.document;
            let options = rows(&document["geometry"]).iter().filter(|item| item["kind"] == "pad").map(|item| {
                let layer = rows(&document["stackup"]).iter().find(|layer| layer["id"] == item["layer_id"]);
                let layer = layer.and_then(|layer| layer["name"].as_str()).unwrap_or("");
                json!({"value": item["id"], "label": format!("{} / {layer}", self.view.label("geometry", item))})
            }).collect();
            fields.push(field(key, label, json!(items), "multichoice", options, false));
        }
        else
        {
            let coordinate = items.len() <= 3 && items.iter().all(|item| !item.is_array());
            for (index, child) in items.iter().enumerate()
            {
                let caption = if coordinate { ["x", "y", "z"][index].to_owned() } else { (index + 1).to_string() };
                self.walk(child, &format!("{key}.{index}"), &format!("{label} / {caption}"), fields)?;
            }
        }
        Ok(())
    }

    fn scalar_field(&self, value: &Value, name: &str, key: &str, label: &str) -> Result<Value>
    {
        let readonly = matches!(name, "id" | "kind" | "frame_id" | "model" | "thickness_convention" | "fill" | "pad_shape");
        let options = self.scalar_choices(name);
        let editor = if value.is_boolean() { "bool" } else if options.is_some() { "choice" } else { "text" };
        let display = match value
        {
            Value::Bool(_) | Value::String(_) => value.clone(),
            Value::Null => json!(""),
            Value::Number(_) => json!(format_number(value)?),
            _ => unreachable!("단일 필드 원본이 필요합니다."),
        };
        let mut field = field(key, label, display.clone(), editor, options.unwrap_or_default(), readonly);
        if name == "frame_id"
        {
            let frames = &self.view.document["frames"];
            field["display_value"] = if frames["world"]["id"] == *value { json!("기준 좌표계") }
                else if frames["board"]["id"] == *value { json!("기판 좌표계") } else { display };
        }
        Ok(field)
    }

    fn scalar_choices(&self, name: &str) -> Option<Vec<Value>>
    {
        let collection = match name
        {
            "material_id" | "material_ref" => "materials",
            "net_id" => "nets",
            "layer_id" | "end_layer_id" => "stackup",
            "positive_geometry_id" | "reference_geometry_id" => "geometry",
            "role" =>
            {
                let roles = if self.kind == "layer" { ["conductor", "dielectric", "coating", "adhesive", "air"] }
                    else { ["radiator", "ground", "feed", "short", "conductor"] };
                return Some(roles.into_iter().map(labelled_choice).collect());
            }
            "polarity" => return Some(vec![choice("1", "+1"), choice("-1", "-1")]),
            _ => return None,
        };
        let mut options = Vec::new();
        if matches!(name, "material_id" | "material_ref" | "net_id")
        {
            options.push(choice("", "선택 없음"));
        }
        else if self.kind == "new_port" && collection == "geometry"
        {
            options.push(choice("", "도체를 선택하십시오"));
        }
        options.extend(rows(&self.view.document[collection]).iter().map(|item| {
            json!({"value": item["id"], "label": self.view.label(collection, item)})
        }));
        Some(options)
    }
}

pub(super) fn find<'a>(items: &'a [Value], id: &str) -> Result<&'a Value>
{
    items.iter().find(|item| item["id"] == id).ok_or_else(missing_selection)
}

fn missing_selection() -> Error
{
    Error::Conflict("선택한 객체가 없거나 지원하지 않는 종류입니다.").at_field("selection")
}

fn missing(dimension: &str, unit: &str) -> Value
{
    json!({"value_si": null, "dimension": dimension, "display_unit": unit, "status": "missing", "source_refs": []})
}

pub(super) fn empty_box() -> Value
{
    let axis = vec![missing("length", "mm"); 3];
    json!({"start": axis, "stop": axis})
}

fn joined(items: &[Value]) -> String
{
    items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n")
}

fn quantity_mode(quantity: &Value, parameter: &str) -> &'static str
{
    if !parameter.is_empty() { "parameter" } else if quantity["value_si"].is_null() { "missing" } else { "value" }
}

/// @brief 표시 단위에서 유한하게 표현하지 못하면 원래 SI 값과 안내를 반환한다.
pub(in crate::project) fn display_quantity<'a>(quantity: &'a Value, unit: Option<&'a str>) -> Result<(String, &'a str, &'static str)>
{
    let dimension = quantity["dimension"].as_str().filter(|dimension| unit.is_none() || *dimension == "length")
        .ok_or(Error::Unit("표시할 수량의 물리 차원이 다릅니다."))?;
    let unit = unit.or_else(|| quantity["display_unit"].as_str()).ok_or(Error::Unit("저장한 수량의 표시 단위가 없습니다."))?;
    let scale = unit_scale(unit, dimension).ok_or(Error::Unit("저장한 수량의 표시 단위와 물리 차원이 다릅니다."))?;
    let Some(number) = quantity["value_si"].as_f64()
    else
    {
        return Ok((String::new(), unit, ""));
    };
    let converted = number / scale;
    if converted.is_finite() && (number == 0.0 || converted != 0.0)
    {
        return Ok((format_number(&json!(converted))?, unit, ""));
    }
    let si = UNITS.iter().find_map(|(name, dim, scale)| (*dim == dimension && *scale == 1.0).then_some(*name))
        .ok_or(Error::Unit("저장한 수량의 SI 단위를 찾을 수 없습니다."))?;
    Ok((format_number(&json!(number))?, si, "원래 표시 단위로 값을 표현할 수 없어 SI 단위로 표시합니다. 저장된 값과 단위는 유지됩니다."))
}

fn format_number(value: &Value) -> Result<String>
{
    String::from_utf8(catalog_bytes(value)?).map_err(|_| Error::Integrity("편집용 수량 표시를 읽을 수 없습니다."))
}

fn choice(value: &str, label: &str) -> Value
{
    json!({"value": value, "label": label})
}

fn labelled_choice(value: &str) -> Value
{
    choice(value, value_label(value))
}

fn choose(key: &str, label: &str, value: impl serde::Serialize, options: Vec<Value>) -> Value
{
    field(key, label, json!(value), "choice", options, false)
}

fn text(key: &str, label: &str, value: impl serde::Serialize) -> Value
{
    field(key, label, json!(value), "text", Vec::new(), false)
}

fn read_only(key: &str, label: &str, value: impl serde::Serialize) -> Value
{
    field(key, label, json!(value), "text", Vec::new(), true)
}

/// @brief 표시 값, 상태와 도움말을 공개 필드 형식에 유지한다.
fn field(key: &str, label: &str, value: Value, editor: &str, options: Vec<Value>, readonly: bool) -> Value
{
    let mut result = json!({"key": key, "label": label, "editor": editor, "value": value, "choices": options, "readonly": readonly});
    let name = key.rsplit('.').next().unwrap_or(key);
    if readonly && matches!(name, "status" | "kind" | "model" | "thickness_convention" | "fill" | "pad_shape")
    {
        result["display_value"] = json!(value_label(result["value"].as_str().unwrap_or("")));
    }
    if matches!(name, "id" | "frame_id")
    {
        result["advanced"] = json!(true);
    }
    if let Some(help) = help(name)
    {
        result["help"] = json!(help);
    }
    result
}

fn field_label(label: &str) -> &str
{
    match label
    {
        "name" => "이름",
        "description" => "설명",
        "id" => "식별자",
        "kind" => "형식",
        "role" => "역할",
        "frame_id" => "좌표계",
        "model" => "재료 모델",
        "width" => "폭",
        "height" => "높이",
        "outline" => "외곽",
        "thickness_convention" => "두께 규약",
        "epsilon_r" => "상대 유전율",
        "tan_delta" => "손실 탄젠트",
        "conductivity" => "전도도",
        "validity_hz" => "유효 주파수",
        "min" => "하한",
        "max" => "상한",
        "z_min" => "하부 위치",
        "thickness" => "두께",
        "order" => "층 순서",
        "material_id" => "재료",
        "layer_id" => "층",
        "net_id" => "네트",
        "material_ref" => "재료",
        "source_ref" => "출처",
        "include_in_em" => "해석에 포함",
        "include_in_export" => "내보내기에 포함",
        "start" => "시작점",
        "end" => "끝점",
        "center" => "중심",
        "radius" => "반지름",
        "start_angle" => "시작 각도",
        "sweep_angle" => "회전 각도",
        "positive_geometry_id" => "양극 도체",
        "reference_geometry_id" => "기준 도체",
        "resistance" => "기준 저항",
        "reference_plane" => "기준면",
        "polarity" => "극성",
        "direction" => "방향",
        "source_refs" => "출처 기록",
        "assumptions" => "가정 기록",
        "excitation_box" => "급전 영역",
        "stop" => "끝점",
        "outer" => "외곽 꼭짓점",
        "holes" => "비어 있는 영역",
        "pad_shape" => "패드 형태",
        "size" => "패드 치수",
        "rotation" => "회전각",
        "end_layer_id" => "도착 층",
        "finished_hole_diameter" => "완성 구멍 지름",
        "plating_thickness" => "도금 두께",
        "tool_hole_diameter" => "제작 드릴 지름",
        "fill" => "구멍 충진",
        "pad_ids" => "연결 패드",
        _ => label,
    }
}

pub(in crate::project) fn value_label(label: &str) -> &str
{
    match label
    {
        "length" => "길이",
        "frequency" => "주파수",
        "time" => "시간",
        "angle" => "각도",
        "impedance" => "임피던스",
        "inductance" => "인덕턴스",
        "capacitance" => "커패시턴스",
        "conductivity" => "전도도",
        "power" => "전력",
        "dimensionless" => "무차원",
        "user_entered" => "직접 입력",
        "source_default" => "자료 기본값",
        "estimated" => "추정값",
        "missing" => "미정",
        "not_applicable" => "해당 없음",
        "unsupported" => "미지원",
        "conflicting" => "값 충돌",
        "conductor" => "도체",
        "dielectric" => "유전체",
        "coating" => "코팅",
        "adhesive" => "접착층",
        "air" => "공기층",
        "radiator" => "방사체",
        "ground" => "접지",
        "feed" => "급전",
        "short" => "단락부",
        "rectangle" => "직사각형",
        "circle" => "원형",
        "line_path" => "선 패턴",
        "arc_path" => "원호 패턴",
        "lumped" => "집중소자 포트",
        "isotropic_constant" => "등방성 상수 모델",
        "finished" => "완성 두께",
        "isotropic_constant_total_tan_delta" => "등방성 상수 모델 (Df로 총 손실 지정)",
        "planar_region" => "면 패턴",
        "pad" => "패드",
        "via" => "도금 비아",
        "none" => "충진 없음",
        "material" => "재료",
        "layer" => "적층",
        "net" => "네트",
        "geometry" => "형상",
        "port" => "포트",
        _ => label,
    }
}

fn help(name: &str) -> Option<&'static str>
{
    Some(match name
    {
        "mode" => "직접 값을 입력하거나, 아직 모르는 값은 미정으로 남길 수 있습니다.",
        "unit" => "단위만 바꾸면 물리값은 유지됩니다. 숫자와 단위를 함께 바꾸면 새 값으로 입력됩니다.",
        "dimension" => "입력하는 물리량의 종류입니다. 표시 단위와 같은 종류를 선택하십시오.",
        "expression" => "단위를 포함한 수식을 입력하고, 사용한 변수는 아래에서 매개변수와 연결하십시오.",
        "bindings" => "표현식의 변수와 매개변수를 연결합니다. 매개변수 이름을 바꿔도 연결은 유지됩니다.",
        "parameter_id" => "선택한 매개변수가 바뀌면 이 값도 함께 바뀝니다.",
        "status" => "값의 입력 상태입니다. 미정은 0과 다르며, 이 표시는 설계 검증 합격 여부를 뜻하지 않습니다.",
        _ => return None,
    })
}
