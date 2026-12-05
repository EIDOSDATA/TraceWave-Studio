//! @brief 공개 속성 필드의 변경을 원래 도메인 저장 명령에 연결한다.

use super::{PRIMARY, View, fields::{empty_box, find}, rows};
use crate::project::{DesignKind, MetadataKind, ParameterKind, design_validation::scalar, network_import::quantity::unit_scale};
use crate::{Error, Result};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(in crate::project) enum EditorCommand
{
    Metadata(MetadataKind, Value),
    Parameter(ParameterKind, Value),
    Design(DesignKind, Value),
}

/// @brief 같은 조회 필드, 원본 수량과 선택지를 사용하여 새 원본과 역명령의 입력을 만든다.
pub(in crate::project) fn prepare(document: &Value, selection: &Value, changes: &Value) -> Result<EditorCommand>
{
    let keys = selection.as_object().filter(|value| value.len() == 2 && value.contains_key("id") && value.contains_key("kind"))
        .ok_or(Error::Schema("선택에는 kind와 id가 필요합니다.").at_field("selection"))?;
    let kind = keys["kind"].as_str().ok_or(Error::Conflict("선택한 객체가 없거나 지원하지 않는 종류입니다.").at_field("selection"))?;
    let id = identity(&keys["id"], "selection.id")?;
    let view = View::new(document)?;
    let fields = view.fields(kind, id)?;
    let overrides = Overrides::read(&view, &fields, changes)?;
    let fresh = kind.starts_with("new_");
    if (fresh || overrides.changed.contains_key("name")) && !valid_name(overrides.value("name"))
    {
        return Err(Error::Schema("이름은 앞뒤 공백과 제어 문자가 없는 1~256자여야 합니다.").at_field("name"));
    }
    if overrides.changed.is_empty() && !fresh
    {
        return Err(Error::Conflict("변경된 속성이 없습니다.").at_field("values"));
    }
    if kind == "project"
    {
        return Ok(EditorCommand::Metadata(MetadataKind::Set,
            json!({"name":overrides.value("name"), "description":overrides.value("description")})));
    }
    let original = match kind
    {
        "parameter" => document["parameters"][id].clone(),
        "board" => document["board"].clone(),
        _ if fresh => Value::Object(view.new_record_parts(kind, id)?.into_iter().map(|(key, value)| (key.to_owned(), value)).collect()),
        _ => {
            let (_, collection) = PRIMARY.iter().find(|(name, _)| *name == kind)
                .ok_or(Error::Conflict("선택한 객체가 없거나 지원하지 않는 종류입니다.").at_field("selection"))?;
            find(rows(&document[*collection]), id)?.clone()
        }
    };
    if matches!(kind, "parameter" | "new_parameter")
    {
        return overrides.parameter(id, original, fresh);
    }
    let mut edited = original.clone();
    if edited.get("name").is_none() && overrides.changed.contains_key("name")
    {
        edited["name"] = overrides.value("name").clone();
    }
    if kind == "port" && edited.get("excitation_box").is_none() && overrides.includes("excitation_box")
    {
        edited["excitation_box"] = empty_box();
    }
    overrides.update(&mut edited, "")?;
    if edited == original && !fresh
    {
        return Err(unchanged());
    }
    let kind = kind.strip_prefix("new_").unwrap_or(kind);
    let command = DesignKind::parse(&format!("{kind}.set")).ok_or(Error::Unsupported("지원하지 않는 속성 변경입니다."))?;
    Ok(EditorCommand::Design(command, json!({(kind):edited})))
}

struct Overrides<'a, 'd>
{
    view: &'a View<'d>,
    fields: BTreeMap<&'a str, &'a Value>,
    changed: BTreeMap<&'a str, &'a Value>,
}

impl<'a, 'd> Overrides<'a, 'd>
{
    fn read(view: &'a View<'d>, fields: &'a [Value], edited: &'a Value) -> Result<Self>
    {
        let edited = edited.as_object().filter(|edited| !edited.is_empty())
            .ok_or(Error::Schema("변경할 속성이 필요합니다.").at_field("values"))?;
        let fields: BTreeMap<_, _> = fields.iter().filter_map(|field| Some((field["key"].as_str()?, field))).collect();
        let mut changed = BTreeMap::new();
        for (key, input) in edited
        {
            let field = fields.get(key.as_str()).filter(|field| field["readonly"] == false)
                .ok_or_else(|| Error::at_path("E_SCHEMA", "이 속성은 편집할 수 없습니다.", &format!("values.{key}")))?;
            let choices = rows(&field["choices"]);
            let valid = match field["editor"].as_str()
            {
                Some("bool") => input.is_boolean(),
                Some("bindings") => input.as_object().is_some_and(|bindings| bindings.values().all(Value::is_string)),
                Some("multichoice") => input.as_array().is_some_and(|items| {
                    let unique = items.iter().filter_map(Value::as_str).collect::<BTreeSet<_>>();
                    unique.len() == items.len() && items.iter().all(|item| choices.iter().any(|choice| choice["value"] == *item))
                }),
                Some("coordinate_table") => input.is_array(),
                Some("choice") => input.is_string() && choices.iter().any(|choice| choice["value"] == *input),
                _ => input.is_string(),
            };
            if !valid
            {
                let message = match field["editor"].as_str()
                {
                    Some("bool") => "포함 여부는 bool이어야 합니다.",
                    Some("bindings") => "변수 결합은 이름과 매개변수 ID의 사전이어야 합니다.",
                    Some("multichoice") => "중복 없이 표시된 패드를 선택하십시오.",
                    Some("coordinate_table") => "좌표 표의 점 목록이 필요합니다.",
                    Some("choice") if input.is_string() => "허용된 선택지를 사용하십시오.",
                    _ => "편집 필드는 문자열이어야 합니다.",
                };
                return Err(Error::at_path("E_SCHEMA", message, key));
            }
            if *input != field["value"]
            {
                changed.insert(key.as_str(), input);
            }
        }
        Ok(Self { view, fields, changed })
    }

    fn value(&self, key: &str) -> &Value
    {
        self.changed.get(key).copied().or_else(|| self.fields.get(key).map(|field| &field["value"])).unwrap_or(&Value::Null)
    }

    fn includes(&self, key: &str) -> bool
    {
        let prefix = format!("{key}.");
        self.changed.contains_key(key) || self.changed.keys().any(|field| field.starts_with(&prefix))
    }

    fn parameter(&self, id: &str, original: Value, fresh: bool) -> Result<EditorCommand>
    {
        let mode = self.value("mode").as_str().unwrap_or_default();
        let mut allowed = vec!["name", "mode", "unit", "dimension"];
        match mode
        {
            "expression" => allowed.extend(["expression", "bindings"]),
            "value" => allowed.push("value"),
            _ => (),
        }
        if let Some(field) = self.changed.keys().find(|key| !allowed.contains(key))
        {
            return Err(Error::at_path("E_SCHEMA", "현재 입력 방식에서 사용하지 않는 속성입니다.", field));
        }
        let name = self.value("name");
        let unit = self.value("unit").as_str().unwrap_or_default();
        let dimension = self.value("dimension").as_str().unwrap_or_default();
        if mode == "expression"
        {
            let expression = self.value("expression");
            let bindings = self.value("bindings");
            if original.get("expression").is_some() && original["name"] == *name && original["expression"]["text"] == *expression
                && original["expression"]["bindings"] == *bindings && original["quantity"]["dimension"] == dimension
                && original["quantity"]["display_unit"] == unit
            {
                return Err(unchanged());
            }
            return Ok(EditorCommand::Parameter(ParameterKind::Expression,
                json!({"id":id, "name":name, "expression":expression, "bindings":bindings, "dimension":dimension, "display_unit":unit})));
        }
        let raw = &original["quantity"];
        let changed: BTreeSet<_> = ["mode", "value", "unit", "dimension"].into_iter().filter(|key| self.changed.contains_key(key)).collect();
        let quantity = if changed.is_empty() && !fresh
        {
            raw.clone()
        }
        else
        {
            let value = if !fresh && changed.len() == 1 && changed.contains("unit")
            {
                Literal::Display
            }
            else if mode == "missing"
            {
                Literal::Missing
            }
            else
            {
                Literal::Value(self.value("value"), "value")
            };
            literal(raw, dimension, unit, "unit", value)?
        };
        if !fresh && original.get("expression").is_none() && original["name"] == *name && *raw == quantity
        {
            return Err(unchanged());
        }
        Ok(EditorCommand::Parameter(ParameterKind::Set, json!({"id":id, "name":name, "quantity":quantity})))
    }

    fn update(&self, target: &mut Value, key: &str) -> Result<()>
    {
        if !key.is_empty() && !self.includes(key)
        {
            return Ok(());
        }
        let name = key.rsplit('.').next().unwrap_or(key);
        match target
        {
            Value::Object(object) if object.contains_key("value_si") || (object.len() == 1 && object.contains_key("parameter_id")) =>
            {
                *target = self.quantity(target, key)?;
            }
            Value::Object(object) =>
            {
                for (name, value) in object
                {
                    let path = if key.is_empty() { name.clone() } else { format!("{key}.{name}") };
                    self.update(value, &path)?;
                }
            }
            Value::Array(_) if self.fields.get(key).is_some_and(|field| field["editor"] == "coordinate_table") =>
            {
                *target = self.coordinate_table(target, key)?;
            }
            Value::Array(_) if name == "pad_ids" =>
            {
                *target = self.value(key).clone();
            }
            Value::Array(items) =>
            {
                for (index, item) in items.iter_mut().enumerate()
                {
                    self.update(item, &format!("{key}.{index}"))?;
                }
            }
            _ if self.changed.contains_key(key) =>
            {
                let value = self.value(key);
                *target = if key.starts_with("direction.") || target.is_f64()
                {
                    json!(finite(value, key)?)
                }
                else if target.is_i64() || target.is_u64()
                {
                    let integer = value.as_str().and_then(|text| numeric(text).parse::<i64>().ok())
                        .ok_or_else(|| Error::at_path("E_UNIT", "유한한 숫자를 입력하십시오.", key))?;
                    json!(integer)
                }
                else if matches!(name, "material_id" | "material_ref" | "net_id" | "source_ref") && value == ""
                {
                    Value::Null
                }
                else
                {
                    value.clone()
                };
            }
            _ => (),
        }
        Ok(())
    }

    fn quantity(&self, target: &Value, key: &str) -> Result<Value>
    {
        let prefix = format!("{key}.");
        let value = |field: &str| self.value(&format!("{prefix}{field}"));
        let mode = value("mode").as_str().unwrap_or_default();
        let allowed: &[&str] = match mode
        {
            "parameter" => &["mode", "parameter_id"],
            "value" => &["mode", "unit", "value"],
            _ => &["mode", "unit"],
        };
        let changed = self.changed.keys().filter_map(|field| field.strip_prefix(&prefix)).collect::<BTreeSet<_>>();
        if let Some(field) = changed.iter().find(|field| !allowed.contains(field))
        {
            return Err(Error::at_path("E_SCHEMA", "현재 입력 방식에서 사용하지 않는 속성입니다.", &format!("{prefix}{field}")));
        }
        let (raw, _) = self.view.quantity(target)?;
        let dimension = raw["dimension"].as_str().ok_or(Error::Unit("저장 수량의 물리 차원이 없습니다."))?;
        if mode == "parameter"
        {
            return reference(self.view.document, value("parameter_id"), dimension, key);
        }
        let number_field = format!("{prefix}value");
        let number = if changed.len() == 1 && changed.contains("unit")
        {
            Literal::Display
        }
        else if mode == "missing"
        {
            Literal::Missing
        }
        else
        {
            Literal::Value(value("value"), &number_field)
        };
        literal(raw, dimension, value("unit").as_str().unwrap_or_default(), &format!("{prefix}unit"), number)
    }

    fn coordinate_table(&self, target: &Value, key: &str) -> Result<Value>
    {
        let incoming = rows(self.value(key));
        let current = rows(target);
        if incoming.len() != current.len()
        {
            return Err(Error::at_path("E_SCHEMA", "좌표 표에서는 꼭짓점 개수를 바꿀 수 없습니다.", key));
        }
        let displayed = &self.fields[key]["value"];
        let mut result = current.to_vec();
        for (index, point) in incoming.iter().enumerate()
        {
            let [x, y] = rows(point) else
            {
                return Err(Error::at_path("E_SCHEMA", "각 점은 x/y 두 좌표여야 합니다.", key));
            };
            for (axis, cell) in [x, y].into_iter().enumerate()
            {
                let field = format!("{key}.{index}.{axis}");
                let valid = cell.as_object().is_some_and(|row| row.len() == 4 && ["mode", "value", "parameter_id", "unit"]
                    .iter().all(|key| row.get(*key).is_some_and(Value::is_string)));
                if !valid || !matches!(cell["mode"].as_str(), Some("value" | "missing" | "parameter"))
                {
                    return Err(Error::at_path("E_SCHEMA", "좌표 입력 방식과 숫자/매개변수 선택을 확인하십시오.", &field));
                }
                if cell["unit"] != displayed[index][axis]["unit"]
                {
                    return Err(Error::at_path("E_SCHEMA", "좌표 표의 표시 단위는 읽기 전용입니다.", &format!("{field}.unit")));
                }
                if *cell == displayed[index][axis]
                {
                    continue;
                }
                let (raw, _) = self.view.quantity(&current[index][axis])?;
                result[index][axis] = match cell["mode"].as_str()
                {
                    Some("parameter") => reference(self.view.document, &cell["parameter_id"], "length", &field)?,
                    Some("missing") => literal(raw, "length", raw["display_unit"].as_str().unwrap_or_default(), &field, Literal::Missing)?,
                    _ => literal(raw, "length", cell["unit"].as_str().unwrap_or_default(), &field, Literal::Value(&cell["value"], &field))?,
                };
            }
        }
        Ok(json!(result))
    }
}

enum Literal<'a>
{
    Display,
    Missing,
    Value(&'a Value, &'a str),
}

fn literal(raw: &Value, dimension: &str, unit: &str, field: &str, input: Literal<'_>) -> Result<Value>
{
    let factor = unit_scale(unit, dimension).ok_or_else(|| Error::at_path("E_UNIT", "필드의 물리 차원과 단위가 다릅니다.", field))?;
    let (number, status) = match input
    {
        Literal::Display => (raw["value_si"].clone(), raw["status"].clone()),
        Literal::Missing => (Value::Null, json!("missing")),
        Literal::Value(value, key) =>
        {
            let value = finite(value, key)? * factor;
            if !value.is_finite()
            {
                return Err(Error::at_path("E_UNIT", "유한한 숫자를 입력하십시오.", field));
            }
            (json!(value + 0.0), json!("user_entered"))
        }
    };
    Ok(json!({"value_si":number, "dimension":dimension, "display_unit":unit, "status":status, "source_refs":raw["source_refs"]}))
}

fn reference(document: &Value, value: &Value, dimension: &str, field: &str) -> Result<Value>
{
    let id = identity(value, field)?;
    let reference = json!({"parameter_id":id});
    scalar(document, &reference, dimension).map_err(|error|
        match error
        {
            Error::Unit(message) => Error::at_path("E_UNIT", message, field),
            _ => Error::at_path("E_SCHEMA", "참조한 매개변수가 없습니다.", field),
        })?;
    Ok(reference)
}

fn identity<'a>(value: &'a Value, field: &str) -> Result<&'a str>
{
    value.as_str().filter(|id| Uuid::parse_str(id).is_ok_and(|parsed| parsed.to_string() == *id))
        .ok_or_else(|| Error::at_path("E_SCHEMA", "정규 UUID 문자열이 필요합니다.", field))
}

fn valid_name(value: &Value) -> bool
{
    value.as_str().is_some_and(|value| !value.is_empty() && value.chars().count() <= 256
        && value.trim() == value && !value.chars().any(char::is_control))
}

fn numeric(text: &str) -> String
{
    let text = text.trim();
    let bytes = text.as_bytes();
    if !text.contains('_') || bytes.iter().enumerate().any(|(index, value)|
        *value == b'_' && !(index > 0 && bytes[index - 1].is_ascii_digit()
            && bytes.get(index + 1).is_some_and(u8::is_ascii_digit)))
    {
        text.to_owned()
    }
    else
    {
        text.replace('_', "")
    }
}

pub(in crate::project) fn finite(value: &Value, key: &str) -> Result<f64>
{
    value.as_str().and_then(|text| numeric(text).parse::<f64>().ok()).filter(|number| number.is_finite())
        .ok_or_else(|| Error::at_path("E_UNIT", "유한한 숫자를 입력하십시오.", key))
}

fn unchanged() -> Error
{
    Error::Conflict("원본을 변경하지 않는 입력입니다.").at_field("values")
}
