//! @brief 동일 폐곡면의 직접 각도 표본과 포트·구면 전력 근거를 비교한다.

use crate::inspection::Reflection;
use crate::solver::{RadiationFrame, RadiationObservations};
use crate::{Error, Result};
use serde_json::{Value, json};

const VACUUM_OHM: f64 = 4e-7 * std::f64::consts::PI * 299_792_458.;

/// @brief 봉인한 공통 각도와 주파수의 방사 패턴·전력·이득 차이를 계산한다.
pub(super) fn compare(left: &RadiationObservations, right: &RadiationObservations, profile: &Value,
    guards: &Value, index: usize, s11_delta: f64) -> Result<Value>
{
    if left.theta_deg != right.theta_deg || left.phi_deg != right.phi_deg || left.radius_m != right.radius_m
        || left.theta_deg.len() < 7 || left.phi_deg.len() < 12 || left.frames.len() != right.frames.len()
        || guards["passed"] != true
    {
        return Err(Error::Integrity("방사 격자 연구에 봉인한 동일한 구면·각도와 기록 주파수가 필요합니다."));
    }
    let size = left.theta_deg.len() * left.phi_deg.len();
    let mut passed = s11_delta <= limit(profile,"max_s11_complex_delta")?;
    let mut rows = Vec::with_capacity(left.frames.len());
    for (a,b) in left.frames.iter().zip(&right.frames)
    {
        if a.frequency_hz != b.frequency_hz || a.normalized.len() != size || b.normalized.len() != size
        {
            return Err(Error::Integrity("방사 결과의 직접 각도 및 주파수 표본이 일치하지 않습니다."));
        }
        let pattern = a.normalized.iter().zip(&b.normalized).map(|(a,b)| (a-b).abs()).fold(0.,f64::max);
        let [radiated_a,radiated_b] = [number(&a.metrics,"radiated_power_w_s2")?,number(&b.metrics,"radiated_power_w_s2")?];
        let radiated = (radiated_b-radiated_a).abs() / radiated_a.max(radiated_b);
        let delta = |key| Ok::<_,Error>((number(&a.metrics,key)?-number(&b.metrics,key)?).abs());
        let directivity = delta("directivity_dbi")?;
        let gain = delta("gain_dbi")?;
        let realized = delta("realized_gain_dbi")?;
        let efficiency = delta("radiation_efficiency")?;
        let checks = [pattern <= limit(profile,"max_pattern_delta")?,radiated <= limit(profile,"max_radiated_relative_delta")?,
            directivity <= limit(profile,"max_directivity_delta_db")?, gain.max(realized) <= limit(profile,"max_gain_delta_db")?,
            efficiency <= limit(profile,"max_efficiency_delta")?];
        let [pattern_passed,radiated_passed,directivity_passed,gain_passed,efficiency_passed] = checks;
        let row_passed = checks.into_iter().all(|value| value);
        passed &= row_passed;
        rows.push(json!({"frequency_hz":a.frequency_hz,"metrics":{"pattern_max_delta":pattern,"radiated_relative_delta":radiated,
            "directivity_delta_db":directivity,"gain_delta_db":gain,"realized_gain_delta_db":realized,"efficiency_delta":efficiency},
            "checks":{"pattern":pattern_passed,"radiated":radiated_passed,"directivity":directivity_passed,"gain":gain_passed,
                "efficiency":efficiency_passed},"passed":row_passed}));
    }
    Ok(json!({"left":index.to_string(),"right":(index+1).to_string(),"status":if passed {"passed"} else {"failed"},
        "guards":guards,"common_angle_count":size,"interpolation_used":false,"max_s11_complex_delta":s11_delta,
        "frequencies":rows,"physics_validated":false}))
}

/// @brief 원거리장 구면 적분과 같은 직접 주파수의 포트 수지를 따로 계산한다.
pub(super) fn power_audit(data: &RadiationObservations, reflection: &Reflection, profile: &Value) -> Result<Value>
{
    let port_limit = limit(profile,"max_port_balance_relative_error")?;
    let sphere_limit = limit(profile,"max_sphere_relative_error")?;
    let passivity_limit = limit(profile,"max_passivity_excess")?;
    let mut status = "passed";
    let mut rows = Vec::with_capacity(data.frames.len());
    for frame in &data.frames
    {
        let sphere = sphere_power(data,frame)?;
        let incident = number(&frame.metrics,"incident_power_w_s2")?;
        let accepted = number(&frame.metrics,"accepted_power_w_s2")?;
        let radiated = number(&frame.metrics,"radiated_power_w_s2")?;
        let sphere_error = (sphere-radiated).abs() / radiated;
        let excess = 0_f64.max((radiated-accepted)/accepted).max((accepted-incident)/incident);
        let mut row = json!({"frequency_hz":frame.frequency_hz,"incident_power_w_s2":incident,
            "accepted_power_w_s2":accepted,"radiated_power_w_s2":radiated,"sphere_power_w_s2":sphere,
            "inferred_loss_w_s2":accepted-radiated,"independent_absorption_power_w_s2":null,
            "sphere_relative_error":sphere_error,"passivity_excess_fraction":excess,
            "strict_passivity_status":frame.metrics["power_balance_status"]});
        let mut direct = reflection.samples.iter().filter(|sample| (sample.frequency_hz-frame.frequency_hz).abs() <= 1e-5);
        if let (Some(sample),None) = (direct.next(),direct.next())
            && let Some([re,im]) = sample.value
        {
            let reflected = incident * (re*re + im*im);
            let port_error = (incident-reflected-accepted).abs()/incident;
            let passed = port_error <= port_limit && sphere_error <= sphere_limit && excess <= passivity_limit;
            row["reflected_power_w_s2"] = json!(reflected);
            row["port_wave_relative_residual"] = json!(port_error);
            row["status"] = json!(if passed {"within_initial_numerical_budget"} else {"outside_initial_numerical_budget"});
            if !passed
            {
                status = "failed";
            }
        }
        else
        {
            row["reflected_power_w_s2"] = Value::Null;
            row["port_wave_relative_residual"] = Value::Null;
            row["status"] = json!("not_established");
            row["reason"] = json!("missing_exact_port_sample");
            if status != "failed"
            {
                status = "not_established";
            }
        }
        rows.push(row);
    }
    Ok(json!({"status":status,"scope":"port_wave_identity_sphere_integral_and_passivity_budget","frequencies":rows,
        "full_energy_closure":"not_evaluated","independent_volume_and_conductor_loss_integral":"not_evaluated",
        "power_unit":"W*s^2","absolute_power_w":null,"physics_validated":false}))
}

fn sphere_power(data: &RadiationObservations, row: &RadiationFrame) -> Result<f64>
{
    let theta = &data.theta_deg;
    let phi = &data.phi_deg;
    if theta.len() < 7 || phi.len() < 12 || theta.first() != Some(&0.) || theta.last() != Some(&180.)
        || phi.first() != Some(&0.) || phi.last().is_none_or(|value| *value >= 360.) || row.power_norm.len() != theta.len()*phi.len()
    {
        return Err(Error::Integrity("구면 적분에 중복 없는 전체 방사 각도와 복소 표본이 필요합니다."));
    }
    let step = 360. / phi.len() as f64;
    if phi.iter().enumerate().any(|(index,angle)| (angle-index as f64*step).abs() > 1e-10)
    {
        return Err(Error::Integrity("구면 적분에 균일한 주기 phi 격자가 필요합니다."));
    }
    let rings: Vec<_> = row.power_norm.chunks_exact(phi.len()).zip(theta).map(|(field,angle)|
        field.iter().sum::<f64>()*step.to_radians()*angle.to_radians().sin()).collect();
    let integral = rings.windows(2).zip(theta.windows(2)).map(|(field,angle)|
        (field[0]+field[1])*0.5*(angle[1]-angle[0]).to_radians()).sum::<f64>();
    let watts = integral * data.radius_m.powi(2) / (2. * VACUUM_OHM);
    if !watts.is_finite() || watts <= 0.
    {
        return Err(Error::Solver("원거리장 구면 적분은 유한한 양수여야 합니다."));
    }
    Ok(watts)
}

fn number(value: &Value, key: &str) -> Result<f64>
{
    value[key].as_f64().filter(|value| value.is_finite())
        .ok_or(Error::Integrity("방사 판정의 원래 유한 수치가 없습니다."))
}

fn limit(profile: &Value, key: &str) -> Result<f64>
{
    number(profile,key).and_then(|value| {
        if value <= 0.
        {
            return Err(Error::Integrity("방사 판정의 임계값은 양수여야 합니다."));
        }
        Ok(value)
    })
}
