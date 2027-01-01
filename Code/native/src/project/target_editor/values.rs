//! @brief 변경한 목표 편집 필드만 해석하고 저장한 수량, 출처와 단위를 보존한다.

use super::{MAX_SAMPLES,rows,text};
use super::fields::{self,FREQUENCY_UNITS,METRICS,Metric,OBSERVATION,QUANTITIES};
use crate::project::network_import::quantity::unit_scale;
use crate::{Error,Result};
use serde_json::{Value,json};
use std::collections::{BTreeMap,BTreeSet};

type Values = BTreeMap<String,Value>;
type Changed = BTreeSet<String>;

#[cfg(test)]
mod tests;

fn number(value: &Value, key: &str) -> Result<f64>
{
    number_text(value.as_str().unwrap_or_default(), key)
}

/// @brief 입력한 값이 표현 범위보다 작아 0으로 반올림되면 원래 필드에서 정정을 요청한다.
pub(super) fn number_text(text: &str, key: &str) -> Result<f64>
{
    let text = text.trim();
    let number = text.parse::<f64>().ok().filter(|number| number.is_finite())
        .ok_or_else(|| Error::at_path("E_UNIT", "유한한 숫자를 입력하십시오.", key))?;
    if number == 0.0
    {
        let mantissa = text.split(['e', 'E']).next().unwrap_or_default();
        if mantissa.bytes().any(|digit| matches!(digit, b'1'..=b'9'))
        {
            return Err(Error::at_path("E_UNIT", "입력한 수가 너무 작아 0과 구분할 수 없습니다.", key));
        }
    }
    Ok(number)
}

pub(super) fn sources(original: &Value, reason: &str) -> Value
{
    let mut refs = rows(original).to_vec();
    refs.push(json!(format!("사용자 변경 사유: {reason}")));
    json!(refs)
}

fn convert(value: f64, dimension: &str, unit: &str, refs: &Value, field: &str) -> Result<Value>
{
    let scale = unit_scale(unit,dimension).ok_or_else(|| Error::at_path("E_UNIT","해당 물리량에서 지원하는 단위를 선택하십시오.",field))?;
    let si = value*scale;
    if !si.is_finite() || value != 0.0 && si == 0.0
    {
        return Err(Error::at_path("E_UNIT","수량을 유한한 SI 값으로 표현할 수 없습니다.",field));
    }
    Ok(fields::quantity(Some(si+0.0),dimension,unit,"user_entered",refs))
}

fn quantity(original: &Value, values: &Values, prefix: &str, changed: &Changed, dimension: &str, reason: &str) -> Result<Value>
{
    let mode_key = format!("{prefix}.mode");
    let unit_key = format!("{prefix}.unit");
    let value_key = format!("{prefix}.value");
    let mode_changed = changed.contains(&mode_key);
    let unit_changed = changed.contains(&unit_key);
    let value_changed = changed.contains(&value_key);
    if !mode_changed && !unit_changed && !value_changed
    {
        return Ok(original.clone());
    }
    let mode = values[&mode_key].as_str().unwrap_or_default();
    let unit = values[&unit_key].as_str().unwrap_or_default();
    if !matches!(mode,"value" | "missing")
    {
        return Err(Error::at_path("E_SCHEMA","직접 입력 또는 미정을 선택하십시오.",&mode_key));
    }
    if mode == "missing" && value_changed
    {
        return Err(Error::at_path("E_SCHEMA","미정 입력에는 숫자 변경을 함께 보낼 수 없습니다.",&value_key));
    }
    if dimension == "frequency" && !FREQUENCY_UNITS.contains(&unit) || dimension == "impedance" && unit != "ohm"
    {
        return Err(Error::at_path("E_UNIT","해당 물리량에서 지원하는 단위를 선택하십시오.",&unit_key));
    }
    if unit_changed && !mode_changed && !value_changed
    {
        let mut replacement = original.clone();
        replacement["display_unit"] = json!(unit);
        return Ok(replacement);
    }
    let mut replacement = if mode == "missing"
    {
        fields::quantity(None,dimension,unit,"missing",&original["source_refs"])
    }
    else
    {
        convert(number(&values[&value_key],&value_key)?,dimension,unit,&original["source_refs"],prefix)?
    };
    if replacement["value_si"] == original["value_si"]
    {
        replacement["status"] = original["status"].clone();
    }
    else
    {
        replacement["source_refs"] = sources(&original["source_refs"],reason);
    }
    Ok(replacement)
}

fn split_frequency<'a>(text: &'a str, key: &str, code: &'static str, message: &'static str) -> Result<(&'a str,&'a str)>
{
    let mut parts = text.split_whitespace();
    let (Some(number),Some(unit),None) = (parts.next(),parts.next(),parts.next())
    else
    {
        return Err(Error::at_path(code,message,key));
    };
    Ok((number,unit))
}

/// @brief 한 줄의 주파수를 해석하고 원래 표본과 표시 단위가 같으면 출처와 저장 수량을 그대로 사용한다.
fn explicit_sample(
    line: &str, index: usize, previous: &[Value], displayed: &[String], reason: &str,
) -> Result<Value>
{
    let (number_text, unit) = split_frequency(line, "sampling.explicit", "E_SCHEMA",
        "각 표본은 숫자와 단위로 입력하십시오. 예: 2400 MHz")?;
    if !FREQUENCY_UNITS.contains(&unit)
    {
        return Err(Error::Unit("명시 표본은 Hz/kHz/MHz/GHz 단위를 사용하십시오.").at_field("sampling.explicit"));
    }
    if let Some(index) = displayed.iter().position(|shown| shown == line)
    {
        return Ok(previous[index].clone());
    }
    let number = number(&json!(number_text), "sampling.explicit")?;
    let mut candidate = convert(number, "frequency", unit, &json!([]), "sampling.explicit")?;
    let same = previous.iter().filter(|raw| raw["value_si"] == candidate["value_si"]).collect::<Vec<_>>();
    if let Some(exact) = same.iter().find(|raw| raw["display_unit"] == unit)
    {
        candidate = (**exact).clone();
    }
    else if let Some(physical) = same.first()
    {
        candidate = (**physical).clone();
        candidate["display_unit"] = json!(unit);
    }
    else
    {
        candidate["source_refs"] = sources(previous.get(index).map_or(&Value::Null, |row| &row["source_refs"]), reason);
    }
    Ok(candidate)
}

/// @brief 개수나 방식 오류와 특정 표본 문자열의 해석 오류를 구분한다.
fn sampling(
    original: &Value, values: &Values, changed: &Changed, reason: &str, failed: &mut Option<usize>,
) -> Result<Value>
{
    if !changed.iter().any(|key| key.starts_with("sampling."))
    {
        return Ok(original.clone());
    }
    let kind = values["sampling.kind"].as_str().unwrap_or_default();
    if kind == "linear"
    {
        if changed.contains("sampling.explicit")
        {
            return Err(Error::Schema("등간격 방식에서는 명시 표본을 수정할 수 없습니다.").at_field("sampling.explicit"));
        }
        let count = values["sampling.count"].as_str().and_then(|text| text.trim().parse::<i64>().ok())
            .ok_or(Error::Unit("유한한 숫자를 입력하십시오.").at_field("sampling.count"))?;
        return Ok(json!({"kind":kind,"count":count}));
    }
    if kind != "explicit"
    {
        return Err(Error::Schema("등간격 또는 명시 표본을 선택하십시오.").at_field("sampling.kind"));
    }
    if changed.contains("sampling.count")
    {
        return Err(Error::Schema("명시 표본 방식에서는 등간격 개수를 수정할 수 없습니다.").at_field("sampling.count"));
    }
    let lines = values["sampling.explicit"].as_array().filter(|rows| (1..=MAX_SAMPLES).contains(&rows.len()))
        .ok_or(Error::Resource("명시 표본은 1~1001줄이어야 합니다.").at_field("sampling.explicit"))?;
    let previous = rows(&original["frequencies"]);
    let displayed = fields::explicit_lines(original)?;
    let mut output = Vec::with_capacity(lines.len());
    for (index, line) in lines.iter().enumerate()
    {
        let line = line.as_str().unwrap_or_default();
        let candidate = explicit_sample(line, index, previous, &displayed, reason).inspect_err(|_|
        {
            *failed = Some(index);
        })?;
        output.push(candidate);
    }
    Ok(json!({"kind":kind,"frequencies":output}))
}

fn criterion(original: Option<&Value>, metric: &Metric, values: &Values, changed: &Changed, reason: &str) -> Result<Option<Value>>
{
    let prefix = format!("criteria.{}",metric.name);
    let mode_key = format!("{prefix}.mode");
    let value_key = format!("{prefix}.value");
    let value_changed = changed.contains(&value_key);
    if !value_changed && !changed.contains(&mode_key)
    {
        return Ok(original.cloned());
    }
    let mode = values[&mode_key].as_str().unwrap_or_default();
    if !matches!(mode,"absent" | "missing" | "value")
    {
        return Err(Error::at_path("E_SCHEMA","목표의 지정 안 함/미정/직접 입력을 선택하십시오.",&mode_key));
    }
    if mode != "value" && value_changed
    {
        return Err(Error::at_path("E_SCHEMA","수치 목표를 선택한 경우에만 한계를 수정할 수 있습니다.",&value_key));
    }
    if mode == "absent"
    {
        return Ok(None);
    }
    let (value,status) = if mode == "value"
    {
        (json!(number(&values[&value_key],&value_key)?),"user_entered")
    }
    else
    {
        (Value::Null,"missing")
    };
    if let Some(original) = original && original["limit"]["value"] == value
    {
        return Ok(Some(original.clone()));
    }
    let refs = original.map_or(&Value::Null,|row| &row["limit"]["source_refs"]);
    Ok(Some(json!({"metric":metric.name,"operator":metric.operator,
        "limit":{"value":value,"unit":metric.unit,"status":status,"source_refs":sources(refs,reason)}})))
}

fn observation(target: &mut Value, values: &Values, changed: &Changed, reason: &str) -> Result<()>
{
    let mut observation = target["observation"].clone();
    if observation.is_null()
    {
        observation = json!({"frequency":null,"theta_deg":null,"phi_deg":null,"polarization":null,"minimum_gain_dbi":null});
    }
    for (key,_) in OBSERVATION
    {
        let path = format!("observation.{key}");
        if !changed.contains(&path)
        {
            continue;
        }
        let text = values[&path].as_str().unwrap_or_default();
        observation[*key] = match (*key,text.is_empty())
        {
            (_,true) => Value::Null,
            ("polarization",false) => json!(text),
            ("frequency",false) =>
            {
                let (number_text,unit) = split_frequency(text,&path,"E_UNIT","주파수는 숫자와 Hz/kHz/MHz/GHz 단위를 입력하십시오.")?;
                if !FREQUENCY_UNITS.contains(&unit)
                {
                    return Err(Error::at_path("E_UNIT","주파수는 숫자와 Hz/kHz/MHz/GHz 단위를 입력하십시오.",&path));
                }
                let prior = &observation[*key];
                let mut converted = convert(number(&json!(number_text),&path)?,"frequency",unit,&sources(&prior["source_refs"],reason),&path)?;
                if !prior.is_null() && prior["value_si"] == converted["value_si"]
                {
                    converted = prior.clone();
                    converted["display_unit"] = json!(unit);
                }
                converted
            }
            _ => json!(number(&values[&path],&path)?),
        };
    }
    if OBSERVATION.iter().any(|(key,_)| !observation[*key].is_null())
    {
        target["observation"] = observation;
    }
    else if let Some(target) = target.as_object_mut()
    {
        target.remove("observation");
    }
    Ok(())
}

/// @brief 표시와 같은 편집 키만 받아 변경된 값에 당시 입력 사유를 추가한다.
pub(super) fn apply(document: &Value, original: &Value, changes: &Value, reason: &str) -> Result<Value>
{
    apply_with_sample_index(document, original, changes, reason, &mut None)
}

/// @brief 명시 표본을 변환하지 못한 경우에만 해당 행의 위치를 별도로 기록한다.
pub(super) fn apply_with_sample_index(
    document: &Value, original: &Value, changes: &Value, reason: &str, failed: &mut Option<usize>,
) -> Result<Value>
{
    let descriptors = fields::fields_for(document,original)?;
    let mut values = Values::new();
    let mut editable = BTreeSet::new();
    for item in descriptors
    {
        let Some(key) = item["key"].as_str()
        else
        {
            continue;
        };
        values.insert(key.to_owned(),item["value"].clone());
        if item["readonly"] == false
        {
            editable.insert(key.to_owned());
        }
    }
    let changes = changes.as_object().ok_or(Error::Schema("변경 필드는 object여야 합니다.").at_field("values"))?;
    let mut changed = Changed::new();
    for (key,value) in changes
    {
        if !editable.contains(key)
        {
            return Err(Error::at_path("E_SCHEMA","알 수 없거나 읽기 전용인 목표 필드입니다.",key));
        }
        if key == "sampling.explicit"
        {
            let invalid = Error::Resource("명시 표본은 최대 1001개의 짧은 문자열 목록이어야 합니다.").at_field("sampling.explicit");
            let Some(lines) = value.as_array().filter(|rows| rows.len() <= MAX_SAMPLES) else
            {
                return Err(invalid);
            };
            if let Some(index) = lines.iter().position(|row| row.as_str().is_none_or(|line| line.chars().count() > 128))
            {
                *failed = Some(index);
                return Err(invalid);
            }
        }
        else if !value.is_string()
        {
            return Err(Error::at_path("E_SCHEMA","편집 값은 문자열이어야 합니다.",key));
        }
        if values.get(key) != Some(value)
        {
            values.insert(key.clone(),value.clone());
            changed.insert(key.clone());
        }
    }
    let mut output = original.clone();
    output["name"] = values["name"].clone();
    for (key,_,dimension) in QUANTITIES
    {
        // @brief 명시한 숫자는 표시 단위와 한 쌍이다. 숫자가 이전 문자열과 같아도 새 단위로 검증한다.
        let value_key = format!("{key}.value");
        if changed.contains(&format!("{key}.unit"))
            && changes.get(&value_key).and_then(Value::as_str).is_some_and(|value| !value.is_empty())
        {
            changed.insert(value_key);
        }
        let updated = quantity(fields::quantity_at(original,key),&values,key,&changed,dimension,reason)?;
        fields::put_quantity(&mut output,key,updated);
    }
    output["port_id"] = json!(values["port_id"].as_str().filter(|value| !value.is_empty()));
    if changed.contains("reference_plane")
    {
        let name = &values["reference_plane"];
        if name == ""
        {
            output.as_object_mut().ok_or(Error::Integrity("목표 원본의 형식이 다릅니다."))?.remove("reference_plane");
        }
        else
        {
            let entered = text(name,"reference_plane",256)?;
            if entered.chars().any(|char| char < '\u{20}')
            {
                return Err(Error::Schema("기준면 이름에 제어 문자를 사용할 수 없습니다.").at_field("reference_plane"));
            }
            output["reference_plane"] = name.clone();
        }
    }
    if changed.iter().any(|key| key.starts_with("observation."))
    {
        observation(&mut output,&values,&changed,reason)?;
    }
    output["band"]["sampling"] = sampling(&original["band"]["sampling"], &values, &changed, reason, failed)?;
    let existing = rows(&original["criteria"]);
    let mut criteria = Vec::new();
    let ordered = existing.iter().filter_map(|row| row["metric"].as_str())
        .chain(METRICS.iter().filter(|metric| existing.iter().all(|row| row["metric"] != metric.name)).map(|item| item.name));
    for name in ordered
    {
        let metric = METRICS.iter().find(|metric| metric.name == name)
            .ok_or(Error::Unsupported("저장 profile에서 지원하지 않는 목표 지표입니다.").at_field("criteria"))?;
        if let Some(row) = criterion(existing.iter().find(|row| row["metric"] == name),metric,&values,&changed,reason)?
        {
            criteria.push(row);
        }
    }
    output["criteria"] = json!(criteria);
    Ok(output)
}
