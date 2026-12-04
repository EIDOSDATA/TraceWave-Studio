//! @brief 원래 기준과 잠긴 양쪽 치구를 확인하고 내부 두 포트의 복소 자료를 만든다.

use super::*;
use crate::project::network_math::matrix::fixtures;

pub(super) fn resolve(project: &Project, library: &Value, combined: &Value, options: &Value) -> Result<Value>
{
    let left = &options["left_id"];
    let right = &options["right_id"];
    if left == right || combined == left || combined == right
    {
        return Err(Error::Conflict("결합 자료와 양쪽 치구 자료를 서로 다르게 선택하십시오."));
    }
    let read = |identity: &Value| -> Result<Value> {
        let entry = library["datasets"].as_array().into_iter().flatten().find(|row| row["id"] == *identity)
            .ok_or(Error::Conflict("현재 개정에 선택한 치구 자료가 없습니다."))?;
        project.read_network_source(entry)
    };
    Ok(json!({"operation":"deembed_fixtures","fixture_ids":{"left":left,"right":right},
        "left":read(left)?,"right":read(right)?}))
}

pub(super) fn run(source: &Value, options: &Value) -> Result<(Value, Vec<Value>, Value)>
{
    let left = &options["left"];
    let right = &options["right"];
    let networks = [left,source,right];
    let frequency: Vec<f64> = serde_json::from_value(source["frequency_hz"].clone())?;
    for network in networks
    {
        NetworkPage::decode(network)?;
        require_basis(network)?;
        if network["parameter_kind"] != "S" || network["port_ids"].as_array().is_none_or(|ports| ports.len() != 2)
        {
            return Err(Error::Unsupported("양쪽 치구와 결합 자료에 모두 단일종단 두 포트 S 자료가 필요합니다."));
        }
        let axis: Vec<f64> = serde_json::from_value(network["frequency_hz"].clone())?;
        if axis != frequency
        {
            return Err(Error::Conflict("세 자료의 주파수 축이 정확히 같아야 합니다."));
        }
        if network["phasor_convention"] == "unknown" || network["phasor_convention"] != source["phasor_convention"]
            || network["wave_definition"] != source["wave_definition"]
        {
            return Err(Error::Conflict("세 자료의 파 정의와 시간 위상 규약이 같아야 합니다."));
        }
    }
    if left["reference_planes"][0] != source["reference_planes"][0] || right["reference_planes"][1] != source["reference_planes"][1]
    {
        return Err(Error::Conflict("양쪽 치구의 바깥 기준면은 결합 자료의 해당 기준면과 같아야 합니다."));
    }
    let planes = json!([left["reference_planes"][1],right["reference_planes"][0]]);
    let engine = json!({"name":"TraceWave Rust","version":env!("CARGO_PKG_VERSION"),"runtime_checked":true,
        "available":true,"condition_limit":CONDITION_LIMIT,"residual_limit":RESIDUAL_LIMIT});
    let mut values = Vec::with_capacity(frequency.len());
    let mut masks = Vec::with_capacity(frequency.len());
    let mut statuses = Vec::with_capacity(frequency.len());
    let mut diagnostics = Vec::with_capacity(frequency.len());
    for index in 0..frequency.len()
    {
        let reference = real_references(&source["z0_ohm"][index])?;
        for network in networks
        {
            let basis = real_references(&network["z0_ohm"][index])?;
            if basis != [reference[0],reference[0]]
            {
                return Err(Error::Conflict("각 주파수에서 세 자료의 모든 포트에 같은 양의 실수 Z0가 필요합니다."));
            }
        }
        let missing = ["left","combined","right"].into_iter().zip(networks).filter_map(|(label,network)| {
            network["valid_mask"][index].as_array().into_iter().flatten()
                .flat_map(|row| row.as_array().into_iter().flatten()).any(|flag| flag != true).then_some(label)
        }).collect::<Vec<_>>();
        let (sample,mut diagnostic) = if missing.is_empty()
        {
            let [left_sample,combined_sample,right_sample] = networks.map(|network| {
                serde_json::from_value::<Matrix>(network["values_ri"][index].clone())
            });
            fixtures::remove(&left_sample?,&combined_sample?,&right_sample?)
        }
        else
        {
            (None,json!({"status":"missing","missing_inputs":missing}))
        };
        let valid = sample.is_some();
        let status = diagnostic["status"].as_str().ok_or(Error::Integrity("치구 제거 진단의 표본 상태가 없습니다."))?;
        let matrix_status = [[status;2];2];
        values.push(sample.map_or_else(|| json!([[Value::Null,Value::Null],[Value::Null,Value::Null]]), |matrix| json!(matrix)));
        masks.push([[valid;2];2]);
        statuses.push(json!(matrix_status));
        diagnostic["frequency_hz"] = source["frequency_hz"][index].clone();
        diagnostics.push(diagnostic);
    }
    let evidence = json!({"operation":"deembed_fixtures","fixture_ids":options["fixture_ids"],
        "fixture_sha256":{"left":canonical_hash(left)?,"right":canonical_hash(right)?},
        "source_reference_planes":source["reference_planes"],"reference_planes":planes,
        "port_order":{"left":["outside","inside"],"right":["inside","outside"]}});
    let mut dataset = source.clone();
    dataset["reference_planes"] = planes;
    dataset["values_ri"] = Value::Array(values);
    dataset["valid_mask"] = json!(masks);
    dataset["sample_status"] = Value::Array(statuses);
    dataset["sample_origin"] = json!(vec!["derived";frequency.len()]);
    append_network_operation(&mut dataset,source,&evidence,&engine)?;
    Ok((dataset,diagnostics,engine))
}
