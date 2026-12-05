//! @brief 봉인한 PEC 포트 파형과 NF2FF로 복소 표본과 독립 비교 보고서를 계산한다.

use std::{fs, path::Path};

use serde_json::{Value, json};

use super::{CASE, FREQUENCY_HZ, REFERENCE_PLANE, Z0_OHM};
use crate::rf_reference::assess_dipole;
use crate::solver::{add, div, minus, norm, radiation_observations, scale, spectrum, waveform_bytes};
use crate::{Error, Result, canonical_bytes};

const RADIATION_SCHEMA: &str = "rfad.reference-radiation/0.1";

/// @brief 실제 방사장과 파형을 읽어 기존 참조 형식과 공통 복소 네트워크 파일을 만든다.
pub(super) fn write(output: &Path, plan: &Value, provenance: &Value, raw: &Value, waves: [&[u8]; 2],
    far_field: Vec<u8>) -> Result<()>
{
    let recording = &plan["case"]["radiation_recording"];
    let observation = radiation_observations(recording, far_field, waves, Z0_OHM)?;
    let [frame] = observation.frames.as_slice() else
    {
        return Err(Error::Solver("고정 PEC 해석에는 한 주파수의 실제 NF2FF 표본이 필요합니다."));
    };
    let phi = observation.phi_deg.len();
    let normalized: Vec<_> = frame.normalized.chunks_exact(phi).collect();
    let e_theta: Vec<_> = frame.electric[0].chunks_exact(phi).collect();
    let e_phi: Vec<_> = frame.electric[1].chunks_exact(phi).collect();
    let directivity = frame.metrics["directivity_linear"].as_f64()
        .ok_or(Error::Solver("PEC 원거리장의 지향성이 유효하지 않습니다."))?;
    let directional: Vec<Vec<_>> = normalized.iter().map(|row| row.iter().map(|value| value * directivity).collect()).collect();
    let row = json!({"frequency_hz": frame.frequency_hz, "metrics": frame.metrics, "e_theta": e_theta, "e_phi": e_phi,
        "normalized_power": normalized, "directivity": directional});
    let radiation = json!({"schema": RADIATION_SCHEMA, "analysis_plan_id": plan["plan_id"], "recording": recording,
        "frequencies": [row], "electric_field_unit": "V*s/m", "power_unit": "W*s^2", "absolute_power_w": null,
        "physics_validated": false, "status": "computed_unvalidated"});
    let comparison = assess_dipole(&recording["theta_deg"], &row["normalized_power"], &frame.metrics)?;

    let mut metrics = frame.metrics.clone();
    metrics["frequency_hz"] = json!(frame.frequency_hz);
    let summary = json!({"profile": RADIATION_SCHEMA, "frequency_hz": recording["frequency_hz"], "metrics": [metrics],
        "power_unit": "W*s^2", "absolute_power_w": null, "physics_validated": false});
    let sample = normalized_sample(waves)?;
    let normalized_result = json!({"schema": "rfad.openems-reference-result/0.1",
        "analysis_plan_id": plan["plan_id"], "prepared_plan_id": provenance["prepared_plan_id"],
        "samples": [sample], "assessment": {"status": "computed_unvalidated", "physics_validated": false,
            "converged": true, "finite_samples": true},
        "termination": raw["execution"]["termination"], "native_statistics": raw["execution"]["statistics"],
        "mesh_statistics": super::plan::prepare_plan(plan)?.mesh_statistics, "normalization": plan["normalization"],
        "provenance": provenance, "raw_manifest": raw, "reference_scope": plan["model_report"]["reference_scope"],
        "radiation_summary": summary});
    let s11 = &sample["s11"];
    let network = json!({"schema": "rfad.network-data/0.1", "parameter_kind": "S", "unit": "1",
        "frequency_hz": [FREQUENCY_HZ], "port_ids": [plan["case"]["port"]["id"]],
        "port_names": ["PEC 다이폴 급전"], "reference_planes": [REFERENCE_PLANE],
        "values_ri": [[[s11]]], "valid_mask": [[[true]]], "sample_status": [[["valid"]]],
        "z0_ohm": [[[Z0_OHM, 0.0]]], "wave_definition": "power", "phasor_convention": "exp(+j*omega*t)",
        "port_modes": ["single_ended"], "current_orientation": ["into_dut"], "sample_origin": ["computed"],
        "source_refs": [CASE], "provenance": provenance, "conditions": {"max_incident_matrix_condition": 1.0}});
    for (name, value) in [("network.json", network), ("normalized.json", normalized_result),
        ("radiation.json", radiation), ("independent-reference.json", comparison)]
    {
        fs::write(output.join(name), canonical_bytes(&value)?)?;
    }
    let [real, imag] = serde_json::from_value::<[f64; 2]>(s11.clone())?;
    let s1p = format!(concat!(
        "[Version] 2.0\n# Hz S RI R {0}\n[Number of Ports] 1\n[Number of Frequencies] 1\n[Reference] {0}\n",
        "[Matrix Format] Full\n[Network Data]\n{1:.17e} {2:.17e} {3:.17e}\n[End]\n"),
        Z0_OHM, FREQUENCY_HZ, real, imag);
    fs::write(output.join("network.s1p"), s1p.as_bytes())?;
    Ok(())
}

/// @brief 기존 50 Ω 기준면에서 S11과 임피던스, 표시 범위를 같은 원시 파형으로 계산한다.
fn normalized_sample([voltage, current]: [&[u8]; 2]) -> Result<Value>
{
    let voltage = spectrum(&waveform_bytes(voltage)?, FREQUENCY_HZ);
    let current = spectrum(&waveform_bytes(current)?, FREQUENCY_HZ);
    let incident = scale(add(voltage, scale(current, Z0_OHM)), 0.5);
    if norm(incident) <= 1e-18 || norm(current) <= 1e-24
    {
        return Err(Error::Solver("고정 PEC 정규화에 필요한 입사파나 전류가 너무 작습니다."));
    }
    let s11 = div(minus(voltage, incident), incident);
    let impedance = div(voltage, current);
    let magnitude = norm(s11);
    if !magnitude.is_finite() || !impedance.iter().all(|value| value.is_finite())
    {
        return Err(Error::Solver("고정 PEC의 S11과 임피던스는 유한한 복소 값이어야 합니다."));
    }
    let (vswr, status) = if magnitude < 1.0
    {
        (Some((1.0 + magnitude) / (1.0 - magnitude)), "defined")
    }
    else
    {
        (None, "undefined_reflection_ge_one")
    };
    let s11_db = (magnitude > 0.0).then(|| 20.0 * magnitude.log10());
    Ok(json!({"frequency_hz": FREQUENCY_HZ, "s11": s11, "impedance_ohm": impedance,
        "vswr": vswr, "s11_db": s11_db, "vswr_status": status}))
}
