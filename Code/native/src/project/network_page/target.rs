//! @brief 명시한 목표 격자와 고정 복소 표본에서 목표를 평가한다.

use super::*;
use crate::canonical_hash;

const RULES: [(&str, &str, &str); 4] = [
    ("s11_db","le","dB"),("radiation_efficiency","ge","1"),("total_efficiency","ge","1"),("fractional_bandwidth","ge","1"),
];
const CRITERION_REASON: &str = "지정 표본의 판정이며 표본 사이와 실물 정확도는 검증하지 않았습니다.";

impl NetworkPage
{
    /// @brief 같은 주파수와 양의 실수 Z0를 가진 원래 표본만 수치 판정한다.
    pub(in crate::project) fn assess_target(&self, dataset: &Value, target: &Value, context: &Value, metrics: &Value) -> Result<Value>
    {
        if target["physical_mode"] != "radiating_rf" || context["frequency_policy"] != "exact_only"
        {
            return Err(Error::Unsupported("지정한 RF 목표의 정확한 주파수 평가만 지원합니다."));
        }
        literal_quantity(&target["reference_impedance"],"impedance")?;
        for field in ["start","end","reference"]
        {
            if let Some(value) = target["band"].get(field)
            {
                literal_quantity(value,"frequency")?;
            }
        }
        let port_id: Uuid = serde_json::from_value(context["port_id"].clone())?;
        let port = self.port_ids.iter().position(|item| *item == port_id).ok_or(Error::Conflict("자료에 선택한 포트가 없습니다."))?;
        if target["port_id"] != context["target_port_id"]
        {
            return Err(Error::Conflict("명시한 목표 포트 대응이 현재 목표와 다릅니다."));
        }
        let dataset_hash = canonical_hash(dataset)?;
        let efficiency = Efficiencies::read(metrics,&dataset_hash,self.port_ids.len())?;
        let frequencies = frequencies(&target["band"])?;
        let criteria = checked_criteria(&target["criteria"])?;
        let mut results = criteria.iter().filter(|criterion| criterion["metric"] != "fractional_bandwidth")
            .map(|criterion| self.assess_criterion(criterion,&frequencies,port,target,context,dataset,&efficiency)).collect::<Vec<_>>();
        if let Some(criterion) = criteria.iter().find(|criterion| criterion["metric"] == "fractional_bandwidth")
        {
            let reflection = results.iter().find(|row| row["metric"] == "s11_db");
            results.push(bandwidth(criterion,target,reflection));
        }
        let status = if results.iter().any(|row| row["status"] == "fail")
        {
            "fail"
        }
        else if !results.is_empty() && results.iter().all(|row| row["status"] == "conditional")
        {
            "conditional"
        }
        else
        {
            "not_evaluated"
        };
        Ok(json!({"schema":"rfad.target-assessment/0.1","target_id":target["id"],"target_revision_id":target["revision_id"],
            "target_hash":canonical_hash(target)?,"dataset_hash":dataset_hash,"context":context,"status":status,"continuous_band_verified":false,
            "physics_validated":false,"criteria":results,"source_refs":target["source_refs"],"metric_source_refs":efficiency.references}))
    }

    fn assess_criterion(&self, criterion: &Value, frequencies: &[f64], port: usize, target: &Value, context: &Value,
        dataset: &Value, efficiency: &Efficiencies<'_>) -> Value
    {
        let metric = criterion["metric"].as_str().unwrap_or_default();
        let limit = criterion["limit"]["value"].as_f64();
        let points = frequencies.iter().map(|&frequency| {
            let Some(limit) = limit else
            {
                return unassessed(frequency,"목표 한계가 미정입니다.");
            };
            let Ok(index) = self.frequency_hz.binary_search_by(|value| value.total_cmp(&frequency)) else
            {
                return unassessed(frequency,"요구 주파수의 정확한 표본이 없습니다.");
            };
            if let Some(reason) = self.assessment_basis(index,port,target,context,&dataset["reference_planes"])
            {
                return unassessed(frequency,reason);
            }
            if metric == "s11_db"
            {
                return self.reflection_assessment(frequency,index,port,limit);
            }
            let Some(value) = efficiency.value(metric,frequency) else
            {
                return unassessed(frequency,"동일 원본의 유효한 효율 표본이 없거나 물리 범위를 벗어났습니다.");
            };
            assessed(frequency,Some(value),"finite",value >= limit)
        }).collect::<Vec<_>>();
        let available = points.iter().filter(|point| point["status"] != "not_evaluated").count();
        let sample_status = if points.iter().any(|point| point["status"] == "fail")
        {
            "fail"
        }
        else if available == points.len() && !points.is_empty()
        {
            "pass"
        }
        else
        {
            "not_evaluated"
        };
        let status = if sample_status == "pass" {"conditional"} else {sample_status};
        json!({"metric":metric,"operator":criterion["operator"],"limit":criterion["limit"],"status":status,
            "sample_status":sample_status,"points":points,"coverage":{"required":points.len(),"available":available,"missing":points.len()-available},
            "reason":CRITERION_REASON})
    }

    fn assessment_basis(&self, index: usize, port: usize, target: &Value, context: &Value, planes: &Value) -> Option<&'static str>
    {
        if target["port_id"].is_null()
        {
            return Some("목표 포트와 명시적 자료 포트 대응이 미정입니다.");
        }
        let plane = &context["reference_plane"];
        if !target["reference_plane"].is_null() && target["reference_plane"] != *plane
        {
            return Some("평가 기준면이 설계 목표에 저장된 기준면과 다르거나 미정입니다.");
        }
        if plane.is_null() || planes[port] != *plane
        {
            return Some("목표 평가 기준면과 자료 기준면이 다르거나 미정입니다.");
        }
        if self.wave_definition == "unknown" || self.port_modes[port] != "single_ended" || self.current_orientation[port] != "into_dut"
        {
            return Some("파 정의 또는 포트/전류 규약이 미정입니다.");
        }
        let expected = target["reference_impedance"]["value_si"].as_f64().filter(|value| *value > 0.0).map(|value| [value,0.0]);
        let reference = self.z0_ohm.as_ref().and_then(|rows| rows[index][port]);
        if expected.is_none() || reference != expected
        {
            return Some("목표와 자료의 양의 실수 Z0가 다르거나 미정입니다. 명시적 재정규화가 필요합니다.");
        }
        None
    }

    fn reflection_assessment(&self, frequency: f64, index: usize, port: usize, limit: f64) -> Value
    {
        let Some([real,imaginary]) = self.value(index,port,port).filter(|_| self.is_s()) else
        {
            return unassessed(frequency,"유효한 S 대각 표본이 없습니다.");
        };
        let magnitude = real.hypot(imaginary);
        if magnitude == 0.0
        {
            return assessed(frequency,None,"negative_infinity",true);
        }
        let value = 20.0 * magnitude.log10();
        if !value.is_finite()
        {
            return unassessed(frequency,"반사계수 지표가 유한 범위를 벗어났습니다.");
        }
        assessed(frequency,Some(value),"finite",value <= limit)
    }
}

fn checked_criteria(input: &Value) -> Result<&[Value]>
{
    let criteria = input.as_array().ok_or(Error::Schema("목표의 판정 기준 목록이 필요합니다."))?;
    let mut seen = BTreeSet::new();
    for criterion in criteria
    {
        let metric = criterion["metric"].as_str().ok_or(Error::Schema("목표 지표가 필요합니다."))?;
        let (_, operator, unit) = RULES.iter().find(|(known,_,_)| *known == metric)
            .ok_or(Error::Unsupported("지원하지 않는 목표 지표입니다."))?;
        if !seen.insert(metric)
        {
            return Err(Error::Conflict("같은 목표 지표를 여러 번 평가할 수 없습니다."));
        }
        let limit = &criterion["limit"];
        if criterion["operator"] != *operator || limit["unit"] != *unit || limit.get("value").is_none()
        {
            return Err(Error::Schema("목표 판정 한계의 연산자, 값 또는 단위가 다릅니다."));
        }
        if !limit["value"].is_null()
        {
            let value = limit["value"].as_f64().ok_or(Error::Schema("목표 한계가 수치가 아닙니다."))?;
            let supported = match metric
            {
                "s11_db" => value <= 0.0,
                "fractional_bandwidth" => (0.0..=2.0).contains(&value),
                _ => (0.0..=1.0).contains(&value),
            };
            if !value.is_finite() || !supported
            {
                return Err(Error::Schema("목표 한계가 지표의 정의역을 벗어났습니다."));
            }
        }
    }
    Ok(criteria)
}

/// @brief 공개 평가에 사용한 원래 등간격 계산 순서와 명시 표본을 반환한다.
pub(in crate::project) fn frequencies(band: &Value) -> Result<Vec<f64>>
{
    let hz = |value: &Value| {
        literal_quantity(value,"frequency")?;
        value["value_si"].as_f64().filter(|value| *value > 0.0)
            .ok_or(Error::Schema("명시 목표의 양의 주파수 수량이 필요합니다."))
    };
    let grid = &band["sampling"];
    let values = match grid["kind"].as_str()
    {
        Some("explicit") =>
        {
            let values = grid["frequencies"].as_array().filter(|values| (1..=1001).contains(&values.len()))
                .ok_or(Error::Resource("명시 목표의 요구 표본 수가 범위를 벗어났습니다."))?;
            values.iter().map(hz).collect::<Result<Vec<_>>>()?
        }
        Some("linear") =>
        {
            let start = hz(&band["start"])?;
            let end = hz(&band["end"])?;
            let count = grid["count"].as_u64().filter(|value| (2..=1001).contains(value))
                .ok_or(Error::Resource("선형 목표 표본 수가 범위를 벗어났습니다."))? as usize;
            linear_targets(start, end, count)
        }
        _ => return Err(Error::Unsupported("지원하는 목표 표본 방식은 명시 또는 선형입니다.")),
    };
    if values.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return Err(Error::Schema("목표 주파수는 중복 없이 증가해야 합니다."));
    }
    Ok(values)
}

fn literal_quantity(value: &Value, dimension: &str) -> Result<()>
{
    if value.get("parameter_id").is_some()
    {
        return Err(Error::Unsupported("목표 입력은 현재 직접 입력한 수량을 사용합니다."));
    }
    if value["dimension"] != dimension || value.get("value_si").is_none()
        || (!value["value_si"].is_null() && value["value_si"].as_f64().is_none_or(|value| !value.is_finite()))
    {
        return Err(Error::Unit("목표의 저장 수량과 물리 차원이 다릅니다."));
    }
    Ok(())
}

fn unassessed(frequency: f64, reason: &str) -> Value
{
    json!({"frequency_hz":frequency,"value":null,"value_state":"missing","status":"not_evaluated","reason":reason})
}

fn assessed(frequency: f64, value: Option<f64>, state: &str, passed: bool) -> Value
{
    json!({"frequency_hz":frequency,"value":value,"value_state":state,"status":if passed {"pass"} else {"fail"},"reason":null})
}

fn bandwidth(criterion: &Value, target: &Value, reflection: Option<&Value>) -> Value
{
    let mut result = json!({"metric":"fractional_bandwidth","operator":criterion["operator"],"limit":criterion["limit"],
        "status":"not_evaluated","sample_status":"not_evaluated","points":[],"coverage":{"required":0,"available":0,"missing":0},
        "sampled_estimate":null,"reason":"FBW에는 명시 S11 한계, 기준 주파수와 임계 교차점의 검증이 필요합니다."});
    let (Some(reflection), Some(reference), Some(limit)) = (reflection,target["band"]["reference"]["value_si"].as_f64(),
        criterion["limit"]["value"].as_f64()) else
    {
        return result;
    };
    let Some(points) = reflection["points"].as_array() else
    {
        return result;
    };
    let passing = |point: &Value| point["status"] == "pass";
    let Some(center) = points.iter().position(|point| point["frequency_hz"].as_f64() == Some(reference) && passing(point)) else
    {
        return result;
    };
    let left = points[..center].iter().rev().take_while(|point| passing(point)).count();
    let right = points[center+1..].iter().take_while(|point| passing(point)).count();
    let low = points[center-left]["frequency_hz"].as_f64().unwrap_or(reference);
    let high = points[center+right]["frequency_hz"].as_f64().unwrap_or(reference);
    let estimate = 2.0 * ((high - low) / high) / (1.0 + low / high);
    result["sampled_estimate"] = json!({"value":estimate,"unit":"1","low_hz":low,"high_hz":high,
        "s11_limit_db":reflection["limit"]["value"],"status":"estimated","meets_limit_at_sampled_span":estimate >= limit});
    result["coverage"] = reflection["coverage"].clone();
    result
}

struct Efficiencies<'a>
{
    frequencies: Vec<f64>,
    data: &'a Value,
    references: Value,
}

impl<'a> Efficiencies<'a>
{
    fn read(data: &'a Value, digest: &str, ports: usize) -> Result<Self>
    {
        if data.is_null()
        {
            return Ok(Self {frequencies:Vec::new(),data,references:json!([])});
        }
        if ports != 1
        {
            return Err(Error::Unsupported("효율 평가는 명시 1포트 여기만 지원합니다."));
        }
        if data["dataset_hash"] != digest || data["physics_validated"] != false
        {
            return Err(Error::Integrity("효율 자료와 평가 네트워크의 고정 원본 조건이 다릅니다."));
        }
        let frequencies = serde_json::from_value::<Vec<f64>>(data["frequency_hz"].clone())?;
        if !(1..=1001).contains(&frequencies.len()) || frequencies.iter().any(|frequency| !frequency.is_finite() || *frequency < 0.0)
            || frequencies.windows(2).any(|pair| pair[0] >= pair[1])
            || ["radiation_efficiency","total_efficiency"].iter().any(|key|
                data[*key].as_array().is_none_or(|values| values.len() != frequencies.len()))
        {
            return Err(Error::Schema("효율 표본과 주파수 축이 일치하지 않습니다."));
        }
        Ok(Self {frequencies,data,references:data["source_refs"].clone()})
    }

    fn value(&self, metric: &str, frequency: f64) -> Option<f64>
    {
        let index = self.frequencies.binary_search_by(|value| value.total_cmp(&frequency)).ok()?;
        self.data[metric][index].as_f64().filter(|value| (0.0..=1.0).contains(value))
    }
}

/// @brief 순서를 고정한 목표 주파수 계산을 측정 정렬의 원본 축 대조와 공유한다.
pub(in crate::project) fn linear_targets(start: f64, end: f64, count: usize) -> Vec<f64>
{
    (0..count).map(|index| match index
    {
        0 => start,
        index if index == count - 1 => end,
        _ => start + (end - start) * (index as f64 / (count - 1) as f64),
    }).collect()
}
