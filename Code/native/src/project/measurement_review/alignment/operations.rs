//! @brief 포트 순열 및 선형 RI 보간의 정규 입력과 고정 계보를 만든다.

use super::super::values::{fields, refs, text};
use super::super::super::network_import::{parse_network_number, validate_source_json};
use super::renormalize;
use crate::{Error, Result, canonical_bytes, canonical_hash};
use num_rational::BigRational;
use num_traits::Zero;
use serde_json::{Value, json};
use std::collections::BTreeSet;

const SAMPLE_LIMIT: usize = 1001;
const PORT_FIELDS: &[&str] = &["port_ids","port_names","reference_planes","port_modes","current_orientation"];
const MATRIX_FIELDS: &[&str] = &["values_ri","valid_mask","sample_status"];
const SAMPLE_FIELDS: &[&str] = &["values_ri","valid_mask","sample_status","sample_origin"];

pub(super) fn normalize(input: &Value, dataset: &Value) -> Result<Value>
{
    fields(input, &["schema","operations","reason","source_refs"])?;
    if input["schema"] != "rfad.measurement-alignment-input/0.1"
    {
        return Err(Error::Version("지원하지 않는 정렬 입력 버전입니다."));
    }
    text(&input["reason"], 512)?;
    refs(&input["source_refs"])?;
    let ports = array(&dataset["port_ids"])?.len();
    let mut sample_count = array(&dataset["frequency_hz"])?.len();
    let operations = input["operations"].as_array().filter(|items| (1..=3).contains(&items.len()))
        .ok_or(Error::Resource("정렬 단계는 1~3개입니다."))?;
    let mut normalized = Vec::with_capacity(operations.len());
    let mut used = BTreeSet::new();
    for item in operations
    {
        let kind = item["kind"].as_str().ok_or(Error::Schema("정렬 연산 종류가 필요합니다."))?;
        if !used.insert(kind)
        {
            return Err(Error::Unsupported("같은 정렬 연산을 반복할 수 없습니다."));
        }
        let operation = match kind
        {
            "permute_ports" =>
            {
                fields(item, &["kind","order"])?;
                permutation(&item["order"], ports)?;
                item.clone()
            }
            "linear_ri" =>
            {
                fields(item, &["kind","frequencies","max_gap"])?;
                let frequencies = normalize_frequencies(&item["frequencies"])?;
                let gap = frequency(&item["max_gap"])?
                    .filter(|gap| *gap > 0.0).ok_or(Error::Schema("보간의 최대 간격은 양수여야 합니다."))?;
                if frequencies.first().is_some_and(|value| *value < 0.0)
                    || frequencies.windows(2).any(|pair| pair[0] >= pair[1])
                {
                    return Err(Error::Schema("정렬 주파수는 중복 없는 비음수 증가 목록입니다."));
                }
                sample_count = frequencies.len();
                json!({"kind":kind,"frequency_hz":frequencies,"max_gap_hz":gap})
            }
            "renormalize" =>
            {
                fields(item, &["kind","references"])?;
                if dataset["parameter_kind"] != "S"
                {
                    return Err(Error::Unsupported("Z0 재정규화의 입력은 S 자료입니다."));
                }
                let requested = item["references"].as_array().filter(|items| items.len() == ports)
                    .ok_or(Error::Schema("현재 순서의 모든 포트에 기준 임피던스를 명시하십시오."))?;
                let references = requested.iter().map(|value| quantity(value, "impedance")?
                    .filter(|value| *value > 0.0).map(|value| [value,0.0])
                    .ok_or(Error::Unit("기준 임피던스는 양의 실수여야 합니다."))).collect::<Result<Vec<_>>>()?;
                json!({"kind":kind,"z0_ohm":vec![references;sample_count]})
            }
            _ => return Err(Error::Unsupported("지원하지 않는 정렬 작업입니다.")),
        };
        normalized.push(operation);
    }
    let specification = json!({"schema":"rfad.measurement-alignment/0.1","operations":normalized,
        "reason":input["reason"],"source_refs":input["source_refs"]});
    validate_source_json(&specification)?;
    if canonical_bytes(&specification)?.len() > 64 * 1024
    {
        return Err(Error::Resource("정규 정렬 입력이 64 KiB를 초과했습니다."));
    }
    Ok(specification)
}

pub(super) fn run(original: &Value, specification: &Value, engine: &Value) -> Result<Value>
{
    let mut result = original.clone();
    let mut lineage = Vec::new();
    let mut diagnostics = Vec::new();
    for operation in array(&specification["operations"])?
    {
        let input_hash = canonical_hash(&result)?;
        if operation["kind"] == "renormalize"
        {
            let (step, rows) = renormalize::run(&mut result, &operation["z0_ohm"], &input_hash, lineage.len())?;
            lineage.push(step);
            diagnostics.extend(rows);
        }
        else
        {
            let step = if operation["kind"] == "permute_ports"
            {
                permute(&mut result, &operation["order"])?
            }
            else
            {
                interpolate(&mut result, &operation["frequency_hz"], &operation["max_gap_hz"])?
            };
            record_operation(&mut result, input_hash, &step)?;
            lineage.push(step);
        }
    }
    let overall = json!({"kind":"alignment","specification":specification,"engine":engine,
        "uncertainty_propagation":"not_performed"});
    record_operation(&mut result, canonical_hash(original)?, &overall)?;
    Ok(json!({"dataset":result,"lineage":lineage,"diagnostics":diagnostics,"engine":engine}))
}

fn normalize_frequencies(input: &Value) -> Result<Vec<f64>>
{
    match input["mode"].as_str()
    {
        Some("explicit") =>
        {
            fields(input, &["mode","values"])?;
            let entries = input["values"].as_array().filter(|rows| (1..=SAMPLE_LIMIT).contains(&rows.len()))
                .ok_or(Error::Resource("명시 표본은 1~1001개입니다."))?;
            entries.iter().map(|item| frequency(item)?.ok_or(Error::Schema("유한 주파수 값을 명시하십시오."))).collect()
        }
        Some("range") =>
        {
            fields(input, &["mode","start","stop","count"])?;
            let count = input["count"].as_u64().filter(|value| (2..=SAMPLE_LIMIT as u64).contains(value))
                .ok_or(Error::Resource("범위 표본 수는 2~1001개입니다."))? as usize;
            let start = frequency(&input["start"])?
                .filter(|start| *start >= 0.0).ok_or(Error::Unit("증가하는 주파수 범위의 양 끝을 명시하십시오."))?;
            let stop = frequency(&input["stop"])?
                .filter(|stop| *stop > start).ok_or(Error::Unit("증가하는 주파수 범위의 양 끝을 명시하십시오."))?;
            let mut result = (0..count).map(|index| {
                let weight = index as f64 / (count - 1) as f64;
                (1.0 - weight) * start + weight * stop
            }).collect::<Vec<_>>();
            result[0] = start;
            result[count - 1] = stop;
            if result.iter().any(|number| !number.is_finite())
            {
                return Err(Error::Numeric("명시 주파수 범위가 유한 수치를 벗어났습니다."));
            }
            Ok(result)
        }
        _ => Err(Error::Schema("지원하지 않는 주파수 입력 방식입니다.")),
    }
}

fn frequency(value: &Value) -> Result<Option<f64>>
{
    quantity(value, "frequency")
}

fn quantity(value: &Value, dimension: &str) -> Result<Option<f64>>
{
    let supplied = value.as_object().is_some_and(|map| map.contains_key("value_si"));
    let unit = if supplied
    {
        fields(value, &["value_si","dimension","display_unit","status","source_refs"])?;
        if value["dimension"] != dimension
        {
            return Err(Error::Unit("정렬 값과 요청한 단위의 차원이 다릅니다."));
        }
        &value["display_unit"]
    }
    else
    {
        fields(value, &["text","unit","source_refs"])?;
        &value["unit"]
    };
    if !value["source_refs"].as_array().is_some_and(|items| items.iter()
        .all(|item| item.as_str().is_some_and(|item| !item.trim().is_empty())))
    {
        return Err(Error::Unit("출처는 비어 있지 않은 문자열의 목록이어야 합니다."));
    }
    let scale = match (dimension,unit.as_str())
    {
        ("frequency",Some("Hz")) | ("impedance",Some("ohm")) => 1.0,
        ("frequency",Some("kHz")) | ("impedance",Some("kohm")) => 1e3,
        ("frequency",Some("MHz")) => 1e6,
        ("frequency",Some("GHz")) => 1e9,
        _ => return Err(Error::Unit("지원하지 않는 정렬 수량 단위입니다.")),
    };
    if supplied
    {
        return match value["status"].as_str()
        {
            Some("user_entered" | "source_default" | "estimated") =>
                value["value_si"].as_f64().filter(|value| value.is_finite()).map(Some)
                    .ok_or(Error::Unit("입력 상태에는 유한 SI 값이 필요합니다.")),
            Some("missing" | "not_applicable" | "unsupported") if value["value_si"].is_null() => Ok(None),
            _ => Err(Error::Unit("보존 수량의 상태와 값이 다릅니다.")),
        };
    }

    let original = value["text"].as_str().filter(|value| value.chars().count() <= 128)
        .ok_or(Error::Schema("값 문자열과 단위 및 출처 입력이 필요합니다."))?.trim();
    if original.is_empty()
    {
        return Ok(None);
    }
    let number = parse_network_number(original)?;
    let scaled = number * scale;
    if !scaled.is_finite() || (number != 0.0 && scaled == 0.0)
    {
        return Err(Error::Unit("정렬 수량이 유한 SI 표현 범위를 벗어났습니다."));
    }
    Ok(Some(scaled))
}

fn permutation(order: &Value, ports: usize) -> Result<Vec<usize>>
{
    let values = order.as_array().filter(|values| values.len() == ports)
        .ok_or(Error::Schema("포트 순서는 각 원래 포트가 한 번씩 있는 완전한 순열입니다."))?;
    let indices = values.iter().map(|index| index.as_u64().filter(|index| *index < ports as u64).map(|index| index as usize)
        .ok_or(Error::Schema("포트 순서는 각 원래 포트가 한 번씩 있는 완전한 순열입니다.")))
        .collect::<Result<Vec<_>>>()?;
    if indices.iter().collect::<BTreeSet<_>>().len() != ports
    {
        return Err(Error::Schema("포트 순서는 각 원래 포트가 한 번씩 있는 완전한 순열입니다."));
    }
    Ok(indices)
}

fn permute(dataset: &mut Value, order: &Value) -> Result<Value>
{
    let indices = permutation(order, array(&dataset["port_ids"])?.len())?;
    let lineage = json!({"kind":"permute_ports","order":order,"source_port_ids":dataset["port_ids"],
        "source_sample_origin":dataset["sample_origin"]});
    let reorder = |values: &Value| Value::Array(indices.iter().map(|&index| values[index].clone()).collect());
    for field in PORT_FIELDS
    {
        dataset[*field] = reorder(&dataset[*field]);
    }
    for field in MATRIX_FIELDS
    {
        dataset[*field] = Value::Array(array(&dataset[*field])?.iter().map(|matrix|
            Value::Array(indices.iter().map(|&index| reorder(&matrix[index])).collect())).collect());
    }
    if !dataset["z0_ohm"].is_null()
    {
        dataset["z0_ohm"] = Value::Array(array(&dataset["z0_ohm"])?.iter().map(reorder).collect());
    }
    Ok(lineage)
}

fn interpolate(dataset: &mut Value, target: &Value, maximum: &Value) -> Result<Value>
{
    let source = frequencies(&dataset["frequency_hz"])?;
    let target_values = frequencies(target)?;
    if target_values[0] < source[0] || target_values.last() > source.last()
    {
        return Err(Error::Unsupported("원래 주파수 범위 밖으로 외삽할 수 없습니다."));
    }
    let matches = target_values.iter().map(|target| source.binary_search_by(|value|
        value.partial_cmp(target).expect("유한 주파수만 비교합니다."))).collect::<Vec<_>>();
    if matches.iter().any(|matched| matched.is_err())
    {
        require_interpolation_basis(dataset)?;
    }
    let maximum = number(maximum)?;
    let ports = array(&dataset["port_ids"])?.len();
    let mut resampled = [Vec::new(),Vec::new(),Vec::new(),Vec::new()];
    let mut references = Vec::new();
    let mut lineage = Vec::new();
    for (index, selected) in matches.into_iter().enumerate()
    {
        let reference = match selected
        {
            Ok(original) =>
            {
                for (field, output) in SAMPLE_FIELDS.iter().zip(&mut resampled)
                {
                    output.push(dataset[*field][original].clone());
                }
                lineage.push(json!([original,original,0.0]));
                original
            }
            Err(right) =>
            {
                let left = right - 1;
                let gap = source[right] - source[left];
                if gap > maximum
                {
                    return Err(Error::Conflict("두 원본 표본의 간격이 명시 최대 간격보다 큽니다."));
                }
                if [left,right].iter().any(|&offset| dataset["valid_mask"][offset].as_array().into_iter().flatten()
                    .flat_map(|row| row.as_array().into_iter().flatten()).any(|valid| valid != true))
                {
                    return Err(Error::Conflict("결측/무효 표본을 건너뛰거나 일부 행렬만 보간할 수 없습니다."));
                }
                let weight = (target_values[index] - source[left]) / gap;
                if !(0.0 < weight && weight < 1.0)
                {
                    return Err(Error::Numeric("내부 보간 가중치가 float64 표현 범위를 벗어났습니다."));
                }
                resampled[0].push(interpolated_matrix(&dataset["values_ri"][left], &dataset["values_ri"][right], ports, weight)?);
                resampled[1].push(json!(vec![vec![true;ports];ports]));
                resampled[2].push(json!(vec![vec!["valid";ports];ports]));
                resampled[3].push(json!("interpolated"));
                lineage.push(json!([left,right,weight]));
                left
            }
        };
        if !dataset["z0_ohm"].is_null()
        {
            references.push(dataset["z0_ohm"][reference].clone());
        }
    }
    let output = json!({"kind":"linear_ri","samples":lineage,"max_gap_hz":maximum,
        "source_frequency_hz":dataset["frequency_hz"],"source_sample_origin":dataset["sample_origin"],
        "uncertainty_propagation":"not_performed"});
    dataset["frequency_hz"] = target.clone();
    for (field, values) in SAMPLE_FIELDS.iter().zip(resampled)
    {
        dataset[*field] = Value::Array(values);
    }
    if !dataset["z0_ohm"].is_null()
    {
        dataset["z0_ohm"] = Value::Array(references);
    }
    Ok(output)
}

fn require_interpolation_basis(dataset: &Value) -> Result<()>
{
    require_basis(dataset)?;
    if dataset["phasor_convention"] == "unknown"
    {
        return Err(Error::Unsupported("보간에 시간/위상 부호 규약이 필요합니다."));
    }
    let impedance = dataset["z0_ohm"].as_array().ok_or(Error::Conflict("기준 임피던스가 미정입니다."))?;
    let mut first = None;
    for row in impedance
    {
        let reference = real_references(row)?;
        if first.as_ref().is_some_and(|first| *first != reference)
        {
            return Err(Error::Unsupported("주파수 의존 Z0의 보간은 지원하지 않습니다."));
        }
        first.get_or_insert(reference);
    }
    Ok(())
}

pub(super) fn require_basis(dataset: &Value) -> Result<()>
{
    if dataset["wave_definition"] == "unknown" || array(&dataset["port_modes"])?.iter().any(|mode| mode != "single_ended")
    {
        return Err(Error::Unsupported("파 정의와 단일종단 포트 모드를 명시하십시오."));
    }
    if array(&dataset["current_orientation"])?.iter().any(|orientation| orientation != "into_dut")
    {
        return Err(Error::Unsupported("DUT 안쪽을 향하는 전류 규약을 명시하십시오."));
    }
    if array(&dataset["reference_planes"])?.iter().any(Value::is_null)
    {
        return Err(Error::Conflict("기준면이 미정입니다. 조건을 명시적으로 확인하십시오."));
    }
    Ok(())
}

pub(super) fn real_references(row: &Value) -> Result<Vec<f64>>
{
    if row.is_null()
    {
        return Err(Error::Conflict("기준 임피던스가 미정입니다."));
    }
    array(row)?.iter().map(|pair| {
        if pair.is_null()
        {
            return Err(Error::Conflict("기준 임피던스가 미정입니다."));
        }
        let real = number(&pair[0])?;
        if real <= 0.0 || number(&pair[1])? != 0.0
        {
            return Err(Error::Unsupported("현재 변환은 양의 실수 기준 임피던스를 지원합니다."));
        }
        Ok(real)
    }).collect()
}

fn interpolated_matrix(left: &Value, right: &Value, ports: usize, weight: f64) -> Result<Value>
{
    let mut matrix = Vec::with_capacity(ports);
    for i in 0..ports
    {
        let mut row = Vec::with_capacity(ports);
        for j in 0..ports
        {
            let a = &left[i][j];
            let b = &right[i][j];
            row.push(json!([lerp(number(&a[0])?,number(&b[0])?,weight)?,
                lerp(number(&a[1])?,number(&b[1])?,weight)?]));
        }
        matrix.push(row);
    }
    Ok(json!(matrix))
}

fn lerp(left: f64, right: f64, weight: f64) -> Result<f64>
{
    if left == right
    {
        return Ok(left);
    }
    let value = left * (1.0 - weight) + right * weight;
    if !value.is_finite()
    {
        return Err(Error::Numeric("보간 결과가 유한 수치 범위를 벗어났습니다."));
    }
    if value == 0.0
    {
        let exact = |value| BigRational::from_float(value).ok_or(Error::Numeric("보간의 원래 수치가 유한해야 합니다."));
        let fraction = exact(weight)?;
        let true_value = exact(left)? * (exact(1.0)? - &fraction) + exact(right)? * fraction;
        if !true_value.is_zero()
        {
            return Err(Error::Numeric("보간의 비영 결과가 표시 가능한 수치 범위보다 작습니다."));
        }
    }
    Ok(value)
}

fn record_operation(dataset: &mut Value, input_hash: String, step: &Value) -> Result<()>
{
    if dataset["provenance"].get("measurement_operations").is_none()
    {
        dataset["provenance"]["measurement_operations"] = json!([]);
    }
    let history = dataset["provenance"]["measurement_operations"].as_array_mut().filter(|history| history.len() < 32)
        .ok_or(Error::Resource("측정 정렬 출처 목록 상한을 초과했습니다."))?;
    let mut preserved = step.clone();
    preserved["input_hash"] = json!(input_hash);
    history.push(preserved);
    Ok(())
}

fn frequencies(value: &Value) -> Result<Vec<f64>>
{
    let result = array(value)?.iter().map(number).collect::<Result<Vec<_>>>()?;
    if result.is_empty()
    {
        return Err(Error::Integrity("정렬 주파수 축을 찾을 수 없습니다."));
    }
    Ok(result)
}

fn number(value: &Value) -> Result<f64>
{
    value.as_f64().filter(|number| number.is_finite()).ok_or(Error::Integrity("정렬 자료의 수치는 유한해야 합니다."))
}

fn array(value: &Value) -> Result<&[Value]>
{
    value.as_array().map(Vec::as_slice).ok_or(Error::Integrity("정렬 자료의 축 또는 원래 조건을 찾을 수 없습니다."))
}
