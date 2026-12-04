//! @brief 설계 스윕의 원래 축, 행 조합과 예산을 정규화한다.

use super::*;
use crate::project::network_import::{parse_network_number, sweep_quantity_value};
use num_rational::BigRational;
use num_traits::{ToPrimitive, Zero};

pub(super) const MAX_CANDIDATES: usize = 128;
const MAX_EXACT_INTEGER: u64 = (1 << 53) - 1;

const REQUIRED: &[&str] = &["schema","type","name","combination","variables","settings",
    "network","target_ids","budget","source_refs"];
const OPTIONAL: &[&str] = &["rows","target_contexts","settings_inputs","budget_inputs"];

/// @brief 축과 행의 원래 순서 및 유한한 후보 개수를 보관한다.
pub(super) struct SweepInput
{
    pub normalized: Value,
    pub count: usize,
}

impl SweepInput
{
    pub(super) fn parse_circuit(raw: &Value, document: &Value, circuit: &Value) -> Result<Self>
    {
        if !raw["settings"].is_null()
            || raw.get("settings_inputs").is_some_and(|value| !value.is_null() && !fields(value,&[],&[]))
        {
            return Err(Error::Unsupported("외부 회로 스윕의 검토에는 EM 설정을 사용하지 않습니다."));
        }
        Self::from_parts(raw,document,|| Ok((axes(&raw["variables"],circuit)?,Value::Null)))
    }

    /// @brief 종류별로 해석한 축과 설정에 공통 조합·목표·예산 계약을 적용한다.
    pub(super) fn from_parts(raw: &Value, document: &Value, normalize: impl FnOnce() -> Result<(Vec<Value>,Value)>) -> Result<Self>
    {
        if raw["name"].as_str().is_none_or(|text| text.trim().is_empty() || text.chars().count() > 256)
        {
            return Err(Error::Schema("연구 이름은 1~256자여야 합니다."));
        }
        validate_sources(&raw["source_refs"])?;
        let (axes,settings) = normalize()?;
        let mut normalized = raw.clone();
        let root = normalized.as_object_mut().expect("연구 입력 객체");
        root.entry("rows").or_insert_with(|| json!([]));
        root.entry("target_contexts").or_insert_with(|| json!([]));
        root.remove("settings_inputs");
        let budget_inputs = root.remove("budget_inputs");
        normalized["variables"] = json!(axes);
        normalized["settings"] = settings;
        normalize_budget(&mut normalized["budget"],budget_inputs.as_ref())?;
        targets(&normalized,document)?;
        let count = count_candidates(&normalized)?;
        if canonical_bytes(&normalized)?.len() > 128 * 1024
        {
            return Err(Error::Resource("스윕 정의의 128 KiB 상한을 초과했습니다."));
        }
        Ok(Self {normalized,count})
    }

    /// @brief Cartesian의 마지막 축, 짝지은 축, 명시 행의 순서를 유지한다.
    pub(super) fn indices(&self, ordinal: usize) -> Vec<usize>
    {
        let axes = self.normalized["variables"].as_array().expect("검증한 스윕 축");
        match self.normalized["combination"].as_str()
        {
            Some("explicit_rows") => self.normalized["rows"][ordinal].as_array().expect("검증한 명시 행")
                .iter().map(|value| value.as_u64().expect("검증한 축 인덱스") as usize).collect(),
            Some("paired") => vec![ordinal;axes.len()],
            _ =>
            {
                let mut remaining = ordinal;
                let mut indices = vec![0;axes.len()];
                for (index,axis) in axes.iter().enumerate().rev()
                {
                    let size = axis["values"].as_array().expect("검증한 축 값").len();
                    indices[index] = remaining % size;
                    remaining /= size;
                }
                indices
            }
        }
    }
}

pub(super) fn validate_contract(raw: &Value) -> Result<()>
{
    if canonical_bytes(raw)?.len() > 64 * 1024
    {
        return Err(Error::Resource("연구 입력 원문이 64 KiB를 초과했습니다."));
    }
    if !fields(raw,REQUIRED,OPTIONAL)
    {
        return Err(Error::Schema("설계 스윕 정의의 필드가 다릅니다."));
    }
    if raw["schema"] != "rfad.design-sweep-spec/0.1"
    {
        return Err(Error::Version("지원하지 않는 설계 스윕 정의입니다."));
    }
    Ok(())
}

fn axes(input: &Value, circuit: &Value) -> Result<Vec<Value>>
{
    let axes = input.as_array().filter(|items| (1..=8).contains(&items.len()))
        .ok_or(Error::Resource("스윕 축은 1~8개여야 합니다."))?;
    let elements = circuit["elements"].as_array().ok_or(Error::Integrity("회로 요소가 없습니다."))?;
    let mut identities = BTreeSet::new();
    axes.iter().map(|axis| {
        if !fields(axis,&["kind","id","dimension","values"],&[]) && !fields(axis,&["kind","id","dimension","range"],&[])
        {
            return Err(Error::Schema("축에는 값 목록 또는 범위 중 하나만 필요합니다."));
        }
        let kind = axis["kind"].as_str().filter(|kind| matches!(*kind,"circuit_value" | "circuit_state"))
            .ok_or(Error::Unsupported("연구 종류에 맞지 않는 축을 섞을 수 없습니다."))?;
        let id = identity(&axis["id"])?;
        let element = elements.iter().find(|row| row["id"] == axis["id"])
            .ok_or(Error::Conflict("축 소자가 기준 회로에 없습니다."))?;
        let dimension = if kind == "circuit_state" { "state" } else {
            element["value"]["dimension"].as_str().ok_or(Error::Integrity("회로 소자값에 차원이 없습니다."))?
        };
        if axis["dimension"] != dimension
        {
            return Err(Error::Unit("축과 원본 필드의 차원이 다릅니다."));
        }
        if !identities.insert((kind,id))
        {
            return Err(Error::Conflict("같은 종류와 ID의 축을 중복 지정할 수 없습니다."));
        }
        let values = if let Some(range) = axis.get("range")
        {
            if dimension == "state"
            {
                return Err(Error::Unsupported("회로 상태는 명시한 목록으로 지정하십시오."));
            }
            range_values(range,dimension)?
        }
        else
        {
            let values = axis["values"].as_array().filter(|items| (1..=MAX_CANDIDATES).contains(&items.len()))
                .ok_or(Error::Resource("축의 값 목록은 1~128개여야 합니다."))?;
            values.iter().map(|value| {
                if dimension != "state"
                {
                    axis_quantity(value,dimension)
                }
                else if matches!(value.as_str(),Some("connected" | "open" | "short" | "dnp"))
                {
                    Ok(value.clone())
                }
                else
                {
                    Err(Error::Unsupported("연결/open/short/dnp 중 명시한 상태가 필요합니다."))
                }
            }).collect::<Result<Vec<_>>>()?
        };
        Ok(json!({"kind":kind,"id":id,"dimension":dimension,"values":values}))
    }).collect()
}

pub(super) fn range_values(input: &Value, dimension: &str) -> Result<Vec<Value>>
{
    if !fields(input,&["start","stop","count"],&[])
    {
        return Err(Error::Schema("범위의 두 끝값과 표본 개수가 필요합니다."));
    }
    let count = input["count"].as_u64().filter(|value| (2..=MAX_CANDIDATES as u64).contains(value))
        .ok_or(Error::Resource("범위 표본 수는 2~128의 정수여야 합니다."))?;
    let first = axis_quantity(&input["start"],dimension)?;
    let last = axis_quantity(&input["stop"],dimension)?;
    let exact = |value: &Value| value["value_si"].as_f64().and_then(BigRational::from_float)
        .ok_or(Error::Conflict("범위 양끝에는 명시한 유한 수량이 필요합니다."));
    let (left,right) = (exact(&first)?,exact(&last)?);
    let mut sources = Vec::new();
    for source in [&first,&last].into_iter().flat_map(|quantity| quantity["source_refs"].as_array().into_iter().flatten())
    {
        if !sources.contains(source)
        {
            sources.push(source.clone());
        }
    }
    if count > 2
    {
        validate_sources(&json!(sources))?;
    }
    let state = if first["status"] == "estimated" || last["status"] == "estimated" { "estimated" } else { "user_entered" };
    let mut values = vec![first.clone()];
    for index in 1..count-1
    {
        let right_weight = BigRational::new(index.into(),(count-1).into());
        let left_weight = BigRational::from_integer(1.into()) - &right_weight;
        let exact = &left * left_weight + &right * right_weight;
        let value = exact.to_f64().filter(|value| value.is_finite() && (*value != 0. || exact.is_zero()))
            .ok_or(Error::Resource("범위의 중간 수치를 유한하게 표현할 수 없습니다."))?;
        values.push(json!({"value_si":value,"dimension":dimension,"display_unit":first["display_unit"],"status":state,"source_refs":sources}));
    }
    values.push(last);
    Ok(values)
}

fn normalize_budget(budget: &mut Value, inputs: Option<&Value>) -> Result<()>
{
    if !fields(budget,&["max_candidates","max_native_solves","wall_seconds","ram_bytes","disk_bytes","concurrency"],&[])
    {
        return Err(Error::Schema("명시 자원 예산 객체가 필요합니다."));
    }
    if let Some(inputs) = inputs.filter(|value| !value.is_null())
    {
        if !fields(inputs,&[],&["wall_seconds","ram_bytes","disk_bytes"])
        {
            return Err(Error::Schema("지원하는 시간/RAM/디스크 입력 필드만 지정하십시오."));
        }
        for (key, value) in inputs.as_object().expect("검증한 예산 입력")
        {
            budget[key] = budget_value(key,value)?;
        }
    }
    for (key,low,high) in [("max_candidates",1,128),("max_native_solves",0,128),
        ("ram_bytes",1,MAX_EXACT_INTEGER),("disk_bytes",1,MAX_EXACT_INTEGER)]
    {
        if budget[key].as_u64().is_none_or(|number| !(low..=high).contains(&number))
        {
            return Err(Error::Resource("자원 예산의 정수 범위를 벗어났습니다."));
        }
    }
    if budget["wall_seconds"].as_f64().is_none_or(|number| number <= 0. || number > 604_800.)
    {
        return Err(Error::Resource("전체 실행 시간 예산은 0초 초과, 7일 이하여야 합니다."));
    }
    if budget["concurrency"].as_u64() != Some(1)
    {
        return Err(Error::Unsupported("현재 연구는 동시 실행 1개만 지원합니다."));
    }
    Ok(())
}

fn budget_value(key: &str, value: &Value) -> Result<Value>
{
    if !fields(value,&["text","unit"],&[])
    {
        return Err(Error::Schema("명시 수치 문자열과 지원 예산 단위가 필요합니다."));
    }
    let time = key == "wall_seconds";
    let scale = match (time,value["unit"].as_str())
    {
        (true,Some("s")) => 1_u64,
        (true,Some("min")) => 60,
        (true,Some("h")) => 3600,
        (false,Some("MiB")) => 1 << 20,
        (false,Some("GiB")) => 1 << 30,
        _ => return Err(Error::Schema("명시 수치 문자열과 지원 예산 단위가 필요합니다.")),
    };
    let text = value["text"].as_str().ok_or(Error::Schema("예산 값은 문자열이어야 합니다."))?.trim();
    let numeric = parse_network_number(text)?;
    if numeric <= 0.
    {
        return Err(Error::Resource("예산에는 양의 수치가 필요합니다."));
    }
    let (mantissa,exponent) = text.split_once(['e','E']).map_or((text,Ok(0)), |(mantissa,exp)| (mantissa,exp.parse::<i32>()));
    let (whole,fraction) = mantissa.trim_start_matches('+').split_once('.').unwrap_or((mantissa.trim_start_matches('+'),""));
    let exponent = exponent.ok().and_then(|exp| exp.checked_sub(fraction.len() as i32)).filter(|exp| (-1024..=1024).contains(exp))
        .ok_or(Error::Resource("예산 환산 결과가 유한 범위를 벗어났습니다."))?;
    let coefficient = format!("{whole}{fraction}").parse().map_err(|_| Error::Schema("예산의 10진수가 유효하지 않습니다."))?;
    let exact = BigRational::from_integer(coefficient) * BigRational::from_integer(10.into()).pow(exponent)
        * BigRational::from_integer(scale.into());
    if time
    {
        return exact.to_f64().filter(|number| number.is_finite() && *number > 0.).map(|number| json!(number))
            .ok_or(Error::Resource("예산 환산 결과가 유한 범위를 벗어났습니다."));
    }
    if !exact.is_integer()
    {
        return Err(Error::Resource("메모리 예산은 유한한 양의 정수 바이트여야 합니다."));
    }
    exact.to_integer().to_u64().filter(|number| (1..=MAX_EXACT_INTEGER).contains(number)).map(|number| json!(number))
        .ok_or(Error::Resource("메모리 예산은 유한한 양의 정수 바이트여야 합니다."))
}

fn targets(spec: &Value, document: &Value) -> Result<()>
{
    let targets = spec["target_ids"].as_array().filter(|rows| rows.len() <= 32)
        .ok_or(Error::Resource("목표 목록은 최대 32개여야 합니다."))?;
    let originals = document["targets"].as_array().ok_or(Error::Integrity("목표 원문 목록이 없습니다."))?;
    let mut known = BTreeMap::new();
    for target in targets
    {
        let id = identity(target)?;
        let original = originals.iter().find(|entry| entry["id"] == *target)
            .ok_or(Error::Conflict("선택 목표가 없거나 중복됩니다."))?;
        if known.insert(id,original).is_some()
        {
            return Err(Error::Conflict("선택 목표가 없거나 중복됩니다."));
        }
    }
    let contexts = spec["target_contexts"].as_array().filter(|rows| rows.len() <= targets.len())
        .ok_or(Error::Schema("명시 목표 대응의 개수가 다릅니다."))?;
    let mut seen = BTreeSet::new();
    for row in contexts
    {
        if !fields(row,&["target_id","context"],&[])
        {
            return Err(Error::Schema("명시 목표 ID와 대응이 필요합니다."));
        }
        let id = identity(&row["target_id"])?;
        let target = known.get(&id).filter(|_| seen.insert(id))
            .ok_or(Error::Conflict("대응 목표가 선택되지 않았거나 중복됩니다."))?;
        let context = &row["context"];
        if !fields(context,&["port_id","target_port_id","reference_plane","frequency_policy"],&[])
            || (!context["reference_plane"].is_null() && context["reference_plane"].as_str().is_none_or(|text| text.trim().is_empty()))
        {
            return Err(Error::Schema("목표의 명시 포트와 기준면 대응이 필요합니다."));
        }
        identity(&context["port_id"])?;
        if !context["target_port_id"].is_null()
        {
            identity(&context["target_port_id"])?;
        }
        if context["target_port_id"] != target["port_id"]
        {
            return Err(Error::Conflict("평가 대응의 목표 포트가 선택 목표의 포트와 다릅니다."));
        }
        if context["frequency_policy"] != "exact_only"
        {
            return Err(Error::Unsupported("평가에는 정확한 표본 일치만 지원합니다."));
        }
    }
    Ok(())
}

fn count_candidates(spec: &Value) -> Result<usize>
{
    let sizes = spec["variables"].as_array().expect("검증한 스윕 변수").iter()
        .map(|axis| axis["values"].as_array().expect("검증한 축 값").len()).collect::<Vec<_>>();
    let rows = spec["rows"].as_array().ok_or(Error::Schema("명시 후보 행에는 배열이 필요합니다."))?;
    let count = match spec["combination"].as_str()
    {
        Some("cartesian") => sizes.iter().fold(1_usize, |total,size| total.saturating_mul(*size)),
        Some("paired") =>
        {
            if sizes.iter().any(|size| *size != sizes[0])
            {
                return Err(Error::Conflict("짝지은 축은 값의 개수가 같아야 하며 자동 확장은 하지 않습니다."));
            }
            sizes[0]
        }
        Some("explicit_rows") =>
        {
            if !(1..=MAX_CANDIDATES).contains(&rows.len())
            {
                return Err(Error::Resource("명시 후보 행은 1~128개여야 합니다."));
            }
            for row in rows
            {
                let valid = row.as_array().is_some_and(|items| items.len() == sizes.len() && items.iter().zip(&sizes)
                    .all(|(value,size)| value.as_u64().is_some_and(|index| index < *size as u64)));
                if !valid
                {
                    return Err(Error::Schema("후보 행에는 각 축의 0기반 값 인덱스가 필요합니다."));
                }
            }
            rows.len()
        }
        _ => return Err(Error::Unsupported("지원하는 유한 후보 조합이 아닙니다.")),
    };
    if spec["combination"] != "explicit_rows" && !rows.is_empty()
    {
        return Err(Error::Schema("명시 행은 explicit_rows 조합에서만 사용합니다."));
    }
    if count > spec["budget"]["max_candidates"].as_u64().expect("검증한 후보 상한") as usize
    {
        return Err(Error::Resource("조합 수가 명시 후보 예산 또는 최대 128개를 초과했습니다."));
    }
    Ok(count)
}

pub(super) fn axis_quantity(input: &Value, dimension: &str) -> Result<Value>
{
    if input.is_object() && input.get("source_refs").is_some()
    {
        validate_sources(&input["source_refs"])?;
    }
    sweep_quantity_value(input,dimension)
}

fn validate_sources(input: &Value) -> Result<()>
{
    let sources = input.as_array().filter(|sources| sources.len() <= 128)
        .ok_or(Error::Resource("출처 또는 가정 목록은 최대 128개여야 합니다."))?;
    if sources.iter().any(|source| source.as_str().is_none_or(|text| text.trim().is_empty() || text.chars().count() > 4096))
    {
        return Err(Error::Schema("연구 원문의 출처 목록이 유효하지 않습니다."));
    }
    Ok(())
}

pub(super) fn fields(value: &Value, required: &[&str], optional: &[&str]) -> bool
{
    value.as_object().is_some_and(|object| required.iter().all(|key| object.contains_key(*key))
        && object.keys().all(|key| required.contains(&key.as_str()) || optional.contains(&key.as_str())))
}

pub(super) fn identity(value: &Value) -> Result<Uuid>
{
    value.as_str().and_then(|text| Uuid::parse_str(text).ok().filter(|id| id.to_string() == text))
        .ok_or(Error::Schema("연구에는 정규 UUID가 필요합니다."))
}
