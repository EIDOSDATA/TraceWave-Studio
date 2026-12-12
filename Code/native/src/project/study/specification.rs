//! @brief 기존 단일 축 격자 연구의 수치 입력을 보존하고 네이티브 계산 설정으로 옮긴다.

use crate::{Error, Result};
use serde::Deserialize;
use serde_json::{Value, json};

const RADIATION_LIMITS: [&str; 9] = ["max_pattern_delta","max_radiated_relative_delta","max_directivity_delta_db",
    "max_gain_delta_db","max_efficiency_delta","max_s11_complex_delta","max_sphere_relative_error",
    "max_passivity_excess","max_port_balance_relative_error"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Specification
{
    pub name: String,
    pub grid_levels_mm: Vec<f64>,
    settings: Settings,
    port_profile: Value,
    radiation_profile: Value,
    loss_profile: Option<Value>,
    adaptive_mesh: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings
{
    frequency_hz: FrequencyBand,
    grid_mm: f64,
    air_padding_mm: f64,
    curve_tolerance_mm: f64,
    max_timesteps: u32,
    end_criterion: f64,
    mesh_policy: Option<Value>,
    local_mesh: Option<Value>,
    radiation: Option<Value>,
    field_probe: Option<Value>,
    boundary_conditions: Option<[String; 6]>,
    feature_subdivisions: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FrequencyBand
{
    start: f64,
    stop: f64,
    count: usize,
    points: Option<Vec<f64>>,
}

impl Specification
{
    /// @brief 검토한 연구 원문과 프로파일의 유한 입력을 읽는다.
    pub(super) fn parse(source: &Value) -> Result<Self>
    {
        if ["power_balance","compute_profile","via_junctions","material_bands","symmetry_plane"]
            .iter().any(|key| source["settings"].get(*key).is_some())
        {
            return Err(Error::Unsupported("선택한 손실·국부 격자·수치 연구 옵션은 이 네이티브 연구에서 지원하지 않습니다."));
        }
        let spec: Self = serde_json::from_value(source.clone())?;
        if !(1..=120).contains(&spec.name.trim().chars().count()) || !(1..=6).contains(&spec.grid_levels_mm.len())
            || spec.grid_levels_mm.iter().any(|grid| !(0.05..=5.).contains(grid))
            || spec.grid_levels_mm.windows(2).any(|pair| pair[0] <= pair[1])
            || spec.grid_levels_mm.last() != Some(&spec.settings.grid_mm)
        {
            return Err(Error::Schema("연구 이름, 1~6개 감소 격자 수준과 마지막 기준 격자가 필요합니다."));
        }
        if spec.adaptive_mesh.is_some()
        {
            return Err(Error::Unsupported("오차 기반 적응 격자는 별도의 단계별 연구가 필요합니다."));
        }
        thresholds(&spec.port_profile, &["max_resonance_relative_shift","max_s11_complex_delta"], 3..=u64::MAX, false)?;
        thresholds(&spec.radiation_profile, &RADIATION_LIMITS, 3..=6, true)?;
        if let Some(loss) = &spec.loss_profile
        {
            thresholds(loss, &["max_relative_delta","absolute_fraction_floor"], 3..=6, false)?;
            if !loss["max_relative_delta"].as_f64().is_some_and(|value| (1e-4..=0.1).contains(&value))
                || !loss["absolute_fraction_floor"].as_f64().is_some_and(|value| (1e-8..=1e-3).contains(&value))
            {
                return Err(Error::Schema("독립 손실의 상대 및 절대 비율이 지원하는 범위를 벗어났습니다."));
            }
        }
        if !(1.0..=200.0).contains(&spec.settings.air_padding_mm) || !(0.001..=0.25).contains(&spec.settings.curve_tolerance_mm)
            || !(1e-9..=1e-3).contains(&spec.settings.end_criterion) || !(1000..=200_000).contains(&spec.settings.max_timesteps)
            || !(1..=8).contains(&spec.settings.feature_subdivisions.unwrap_or(1))
        {
            return Err(Error::Resource("격자 연구의 여백·오차·종료·분할 설정이 지원 범위를 벗어났습니다."));
        }
        if spec.settings.air_padding_mm < 10. * spec.grid_levels_mm[0]
            || spec.settings.curve_tolerance_mm > spec.settings.grid_mm / 2.
        {
            return Err(Error::Geometry("공기 여백과 곡선 오차는 연구의 모든 격자 수준을 만족해야 합니다."));
        }
        Ok(spec)
    }

    /// @brief 연구 주파수 및 실제 기준 저항의 계산 조건을 각 격자 후보에 동일하게 적용한다.
    pub(super) fn native_inputs(&self) -> Result<Vec<Value>>
    {
        self.grid_levels_mm.iter().map(|grid| self.settings.native_input(&self.name,*grid)).collect()
    }
}

/// @brief 명시 스윕과 격자 연구가 동일한 단위와 입력 배치를 사용한다.
pub(in crate::project) fn native_pcb_settings(raw: &Value, name: &str) -> Result<Value>
{
    let settings: Settings = serde_json::from_value(raw.clone())?;
    settings.native_input(name,settings.grid_mm)
}

impl Settings
{
    fn native_input(&self, name: &str, grid: f64) -> Result<Value>
    {
        let frequencies = self.frequency_hz.samples()?;
        let center = (frequencies[0] + frequencies[frequencies.len() - 1]) / 2.;
        let faces = self.boundary_conditions.clone().unwrap_or_else(|| std::array::from_fn(|_| "PML_8".to_owned()));
        let mut settings = json!({"schema":crate::solver::NATIVE_PCB_PROFILE,
            "name":name,"conductor_model":"conducting_sheet","frequency_hz":frequencies,"gaussian_hz":[center,center/2.],
            "timesteps":self.max_timesteps,"end_criterion":self.end_criterion,
            "curve_tolerance_mm":self.curve_tolerance_mm,"boundary_conditions":faces,
            "auto_mesh":{"grid_mm":grid,"air_padding_mm":self.air_padding_mm,
                "feature_subdivisions":self.feature_subdivisions.unwrap_or(1)}});
        if let Some(policy) = &self.mesh_policy
        {
            settings["auto_mesh"]["mesh_policy"] = policy.clone();
        }
        if let Some(local) = &self.local_mesh
        {
            settings["auto_mesh"]["local_mesh"] = local.clone();
        }
        if let Some(radiation) = &self.radiation
        {
            settings["radiation"] = radiation.clone();
        }
        if let Some(field) = &self.field_probe
        {
            settings["field_probe"] = field.clone();
        }
        Ok(settings)
    }
}

/// @brief 기존 네이티브 선형 조건의 간격을 먼저 정하고 끝점은 저장값으로 고정한다.
pub(in crate::project) fn linear_samples(start: f64, stop: f64, count: usize) -> Vec<f64>
{
    let step = (stop - start) / (count - 1) as f64;
    let mut points: Vec<_> = (0..count - 1).map(|index| start + index as f64 * step).collect();
    points.push(stop);
    points
}

impl FrequencyBand
{
    fn samples(&self) -> Result<Vec<f64>>
    {
        if !(1e6..=50e9).contains(&self.start) || !(1e6..=50e9).contains(&self.stop)
        {
            return Err(Error::Schema("연구 주파수는 1 MHz~50 GHz 범위여야 합니다."));
        }
        if self.start >= self.stop || self.stop > 2. * self.start
        {
            return Err(Error::Unsupported("연구의 주파수 대역은 증가하고 상한이 하한의 두 배 이하여야 합니다."));
        }
        if !(3..=201).contains(&self.count)
        {
            return Err(Error::Resource("연구 주파수는 3~201개를 지원합니다."));
        }
        if let Some(points) = &self.points
        {
            if points.len() != self.count || points.first() != Some(&self.start) || points.last() != Some(&self.stop)
                || points.windows(2).any(|pair| !pair[0].is_finite() || pair[0] >= pair[1])
            {
                return Err(Error::Schema("직접 주파수 표본은 양 끝점과 개수가 일치하는 증가 배열이어야 합니다."));
            }
            return Ok(points.clone());
        }
        Ok(linear_samples(self.start, self.stop, self.count))
    }
}

fn thresholds(profile: &Value, keys: &[&str], levels: std::ops::RangeInclusive<u64>, radiation: bool) -> Result<()>
{
    if profile.as_object().is_none_or(|object| object.len() != keys.len() + 2)
        || profile["id"].as_str().is_none_or(|id| id.trim().is_empty())
        || profile["minimum_levels"].as_u64().is_none_or(|count| !levels.contains(&count))
        || keys.iter().any(|key| profile[*key].as_f64().is_none_or(|value| !value.is_finite() || value <= 0.
            || radiation && value > if key.ends_with("_db") {3.} else {0.25}))
    {
        return Err(Error::Schema("연구 비교 프로파일에 명시한 유한 수치 기준과 최소 격자 수준이 필요합니다."));
    }
    Ok(())
}

pub(super) fn initial_specification() -> Value
{
    json!({"name":"PCB 격자 연구","grid_levels_mm":[0.5,0.45,0.4],"settings":super::initial_solver_settings(),
        "loss_profile":{"id":"independent-loss-initial/0.1","minimum_levels":3,"max_relative_delta":0.02,"absolute_fraction_floor":1e-5},
        "port_profile":{"id":"project-mesh-initial/0.1","minimum_levels":3,"max_s11_complex_delta":0.02,"max_resonance_relative_shift":0.01},
        "radiation_profile":{"id":"project-radiation-mesh-initial/0.1","minimum_levels":3,"max_pattern_delta":0.02,
            "max_radiated_relative_delta":0.02,"max_directivity_delta_db":0.1,"max_gain_delta_db":0.1,
            "max_efficiency_delta":0.02,"max_s11_complex_delta":0.02,"max_sphere_relative_error":0.03,
            "max_passivity_excess":0.01,"max_port_balance_relative_error":1e-8}})
}
