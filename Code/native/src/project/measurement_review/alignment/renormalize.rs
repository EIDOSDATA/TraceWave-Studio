//! @brief 명시 양의 실수 Z0를 사용하는 복소 S→Z→S 재정규화다.

use crate::project::network_math::{CONDITION_LIMIT, RESIDUAL_LIMIT, real_references, require_basis};
use crate::project::network_math::matrix::{Diagnostic, Kind, Matrix, convert};
use crate::{Error, Result};
use serde_json::{Value, json};

pub(super) fn run(dataset: &mut Value, references: &Value, input_hash: &str, operation_index: usize)
    -> Result<(Value, Vec<Value>)>
{
    require_basis(dataset)?;
    let frequency = dataset["frequency_hz"].as_array().ok_or(Error::Integrity("재정규화 자료의 주파수 축이 없습니다."))?;
    let ports = dataset["port_ids"].as_array().ok_or(Error::Integrity("재정규화 자료의 포트 축이 없습니다."))?.len();
    let mut diagnostics = Vec::with_capacity(frequency.len());
    let mut values = Vec::with_capacity(frequency.len());
    let mut masks = Vec::with_capacity(frequency.len());
    let mut statuses = Vec::with_capacity(frequency.len());
    for (index, hz) in frequency.iter().enumerate()
    {
        let old = real_references(&dataset["z0_ohm"][index])?;
        let new = real_references(&references[index])?;
        let mask = &dataset["valid_mask"][index];
        let missing = mask.as_array().into_iter().flatten().flat_map(|row| row.as_array().into_iter().flatten())
            .any(|value| value != true);
        let (result, mut diagnostic) = if missing
        {
            (None,Diagnostic::missing().detail())
        }
        else
        {
            let scattering: Matrix = serde_json::from_value(dataset["values_ri"][index].clone())?;
            renormalize(&scattering, &old, &new)
        };
        let valid = result.is_some();
        let status = diagnostic["status"].as_str().ok_or(Error::Integrity("재정규화 표본의 상태가 없습니다."))?;
        values.push(result.map_or_else(|| json!(vec![vec![Value::Null;ports];ports]),|matrix| json!(matrix)));
        masks.push(vec![vec![valid;ports];ports]);
        statuses.push(json!(vec![vec![status;ports];ports]));
        diagnostic["operation_index"] = json!(operation_index);
        diagnostic["frequency_hz"] = hz.clone();
        diagnostics.push(diagnostic);
    }

    let engine = json!({"name":"TraceWave Rust","version":env!("CARGO_PKG_VERSION"),"runtime_checked":true,"available":true,
        "condition_limit":CONDITION_LIMIT,"residual_limit":RESIDUAL_LIMIT});
    let origin = dataset["sample_origin"].clone();
    let options = json!({"operation":"renormalize","z0_ohm":references});
    if dataset["provenance"].get("network_operations").is_none()
    {
        dataset["provenance"]["network_operations"] = json!([]);
    }
    dataset["provenance"]["network_operations"].as_array_mut().filter(|items| items.len() < 32)
        .ok_or(Error::Resource("파생 연산의 출처 상한을 초과했습니다."))?
        .push(json!({"input_hash":input_hash,"options":options,"engine":engine,"source_sample_origin":origin}));
    dataset["values_ri"] = Value::Array(values);
    dataset["valid_mask"] = json!(masks);
    dataset["sample_status"] = Value::Array(statuses);
    dataset["sample_origin"] = json!(vec!["derived";diagnostics.len()]);
    dataset["z0_ohm"] = references.clone();
    let lineage = json!({"kind":"renormalize","source_sample_origin":origin,"engine":engine,"input_hash":input_hash});
    Ok((lineage,diagnostics))
}

fn renormalize(scattering: &Matrix, old: &[f64], new: &[f64]) -> (Option<Matrix>, Value)
{
    let (impedance, first) = convert(scattering, Kind::Scattering, Kind::Impedance, old);
    let Some(impedance) = impedance else
    {
        return (None,first.detail());
    };
    let (result, second) = convert(&impedance, Kind::Impedance, Kind::Scattering, new);
    let mut diagnostic = second.detail();
    diagnostic["first_conversion"] = first.detail();
    (result,diagnostic)
}
