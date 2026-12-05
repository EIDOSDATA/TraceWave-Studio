//! @brief 수치 연구의 명시 수량을 기존 PCB 해석 설정으로 옮겨 후보별로 검사한다.

use super::*;
use super::preview_input::{axis_quantity, fields};

const REQUIRED: &[&str] = &["frequency_hz", "grid_mm", "air_padding_mm", "curve_tolerance_mm",
    "max_timesteps", "end_criterion"];
const OPTIONAL: &[&str] = &["mesh_policy", "radiation", "power_balance", "feature_subdivisions", "compute_profile",
    "local_mesh", "boundary_conditions", "field_probe", "via_junctions", "material_bands", "symmetry_plane"];

pub(super) type SettingsError = (Error, &'static str);

/// @brief 사용자에게 공개한 설정 경로와 차원을 찾는다.
pub(super) fn descriptor(id: &Value) -> Result<&'static NumericalField>
{
    let id = id.as_str().ok_or(Error::Schema("수치 설정 ID는 문자열이어야 합니다."))?;
    NUMERICAL_FIELDS.iter().find(|field| field.id == id)
        .ok_or(Error::Unsupported("지원하지 않는 수치 설정 축입니다."))
}

/// @brief 명시 설정 묶음에만 입력을 적용하며 구조와 사용자 원문은 보존한다.
pub(super) fn normalize(raw: &Value, inputs: &Value) -> Result<Value>
{
    if !raw.is_null() && !raw.is_object()
    {
        return Err(Error::Schema("해석 설정은 객체 또는 미정이어야 합니다."));
    }
    let mut settings = raw.clone();
    if inputs.is_null()
    {
        return Ok(settings);
    }
    let inputs = inputs.as_object().filter(|entries| entries.len() <= NUMERICAL_FIELDS.len() + 1)
        .ok_or(Error::Schema("수치 설정 입력 목록이 유효하지 않습니다."))?;
    for (id,value) in inputs
    {
        if id == "radiation.frequency_hz"
        {
            let panel = settings.get_mut("radiation").and_then(Value::as_object_mut)
                .ok_or(Error::Schema("명시 방사 설정과 1~3개의 기록 주파수가 필요합니다."))?;
            let frequencies = value.as_array().filter(|rows| (1..=3).contains(&rows.len()))
                .ok_or(Error::Schema("명시 방사 설정과 1~3개의 기록 주파수가 필요합니다."))?;
            let numeric = frequencies.iter().map(|frequency| {
                axis_quantity(frequency,"frequency")?["value_si"].as_f64()
                    .ok_or(Error::Conflict("기록 주파수는 명시한 유한 수량이어야 합니다."))
            }).collect::<Result<Vec<_>>>()?;
            panel.insert("frequency_hz".to_owned(),json!(numeric));
        }
        else
        {
            let field = descriptor(&json!(id))?;
            let quantity = axis_quantity(value,field.dimension)?;
            assign(&mut settings,field,&quantity).map_err(|(error,_)| error)?;
        }
    }
    Ok(settings)
}

/// @brief 등록된 필드만 쓰며 정수 각도의 SI 왕복에서 최대 2 ULP를 인정한다.
pub(super) fn assign(settings: &mut Value, field: &NumericalField, quantity: &Value) -> std::result::Result<(), SettingsError>
{
    let object = settings.as_object_mut()
        .ok_or((Error::Conflict("명시한 해석 설정이 필요합니다."),"settings"))?;
    let (object,key) = if let Some((section,key)) = field.id.split_once('.')
    {
        let section = object.get_mut(section).and_then(Value::as_object_mut)
            .ok_or((Error::Conflict("대상 설정 묶음을 먼저 명시하십시오."),field.id))?;
        (section,key)
    }
    else
    {
        (object,field.id)
    };
    let numeric = quantity["value_si"].as_f64()
        .ok_or((Error::Conflict("해석 설정의 명시적 수치가 필요합니다."),field.id))? / field.scale;
    if !numeric.is_finite()
    {
        return Err((Error::Unit("표시 단위의 수치를 유한하게 표현할 수 없습니다."),field.id));
    }
    let value = if field.integer
    {
        let nearest = numeric.round_ties_even();
        let tolerance = if field.dimension == "angle"
        {
            let magnitude = numeric.abs();
            2. * (magnitude.next_up() - magnitude)
        }
        else
        {
            0.
        };
        if (numeric - nearest).abs() > tolerance || nearest.abs() > ((1_u64 << 53) - 1) as f64
        {
            return Err((Error::Unit("이 설정에는 정확한 정수가 필요합니다."),field.id));
        }
        json!(nearest as i64)
    }
    else
    {
        json!(numeric)
    };
    object.insert(key.to_owned(),value);
    Ok(())
}

/// @brief 후보가 유지한 원문 주파수, 격자, 방사 및 기록 설정을 유한한 계약으로 검사한다.
pub(super) fn validate(settings: &Value) -> std::result::Result<(), SettingsError>
{
    validate_base(settings, false)
}

pub(in crate::project) fn validate_condition(settings: &Value) -> Result<()>
{
    use crate::project::solver_condition_settings;
    if !fields(settings,REQUIRED,OPTIONAL)
    {
        return Err(Error::Schema("PCB 해석 설정의 필수 필드가 다릅니다.").at_field("settings"));
    }
    solver_condition_settings::validate_definitions(settings)?;
    validate_base(settings,true).map_err(|(error,field)| error.at_field(field))?;
    if let Some(mesh) = settings.get("local_mesh")
    {
        solver_condition_settings::validate_local_mesh(mesh)?;
    }
    solver_condition_settings::validate_compute(settings)
}

fn validate_base(settings: &Value, saving: bool) -> std::result::Result<(), SettingsError>
{
    if settings.is_null()
    {
        return Err((Error::Unsupported("EM 실행을 위한 명시 설정이 미정입니다."),"settings"));
    }
    if !fields(settings,REQUIRED,OPTIONAL)
    {
        return Err((Error::Schema("PCB 해석 설정의 필수 필드가 다릅니다."),"settings"));
    }
    if let Some(faces) = settings.get("boundary_conditions")
    {
        let faces = faces.as_array().filter(|faces| faces.len() == 6 && faces.iter().all(|face|
            matches!(face.as_str(),Some("PML_8" | "MUR" | "PEC" | "PMC"))))
            .ok_or((Error::Schema("X, Y, Z의 최소·최대 면마다 PML_8, MUR, PEC, PMC 중 하나를 지정하세요."),
                "settings.boundary_conditions"))?;
        if faces.iter().any(|face| face != "PML_8")
            && (settings.get("radiation").is_some() || settings.get("power_balance").is_some())
        {
            return Err((Error::Unsupported("방사 기록과 전력·손실 수지에는 여섯 면의 PML_8이 필요합니다."),
                "settings.boundary_conditions"));
        }
    }
    let band = &settings["frequency_hz"];
    if !fields(band,&["start","stop","count"],&["points"])
    {
        return Err((Error::Schema("주파수 시작/끝/표본 수와 선택 직접 표본 목록을 확인하세요."),"settings.frequency_hz"));
    }
    let frequency = |key: &str, path| band[key].as_f64().filter(|value| (1e6..=50e9).contains(value))
        .ok_or((Error::Schema("지원 주파수 범위는 1 MHz~50 GHz입니다."),path));
    let start = frequency("start","settings.frequency_hz.start")?;
    let stop = frequency("stop","settings.frequency_hz.stop")?;
    if start >= stop || stop > start * 2.
    {
        return Err((Error::Unsupported("상수 손실 근사는 stop/start가 2 이하인 대역을 지원합니다."),"settings.frequency_hz"));
    }
    let count = band["count"].as_u64().filter(|count| (3..=201).contains(count))
        .ok_or((Error::Resource("주파수 표본 수는 3~201개입니다."),"settings.frequency_hz.count"))? as usize;
    if let Some(points) = band.get("points")
    {
        let valid = points.as_array().is_some_and(|rows| rows.len() == count
            && rows.first().and_then(Value::as_f64) == Some(start) && rows.last().and_then(Value::as_f64) == Some(stop)
            && rows.windows(2).all(|pair| pair[0].as_f64().zip(pair[1].as_f64()).is_some_and(|(a,b)| a < b)));
        if !valid
        {
            return Err((Error::Schema("직접 표본은 3~201개의 오름차순 주파수이며 시작/끝과 표본 수가 일치해야 합니다."),
                "settings.frequency_hz.points"));
        }
    }
    let number = |key: &str, path, low, high| settings[key].as_f64().filter(|value| (low..=high).contains(value))
        .ok_or((Error::Resource("PCB 수치 설정의 지원 범위를 벗어났습니다."),path));
    let grid = number("grid_mm","settings.grid_mm",0.05,5.)?;
    let air = number("air_padding_mm","settings.air_padding_mm",1.,200.)?;
    let curve = number("curve_tolerance_mm","settings.curve_tolerance_mm",0.001,0.25)?;
    number("end_criterion","settings.end_criterion",1e-9,1e-3)?;
    if air < 10. * grid
    {
        return Err((Error::Geometry("공기 여백은 모델 최대 격자 간격의 10배 이상이어야 합니다."),"settings.air_padding_mm"));
    }
    if curve > grid / 2.
    {
        return Err((Error::Geometry("곡선 근사 오차는 모델 최대 격자 간격의 절반 이하여야 합니다."),"settings.curve_tolerance_mm"));
    }
    if settings["max_timesteps"].as_u64().is_none_or(|value| !(1000..=200_000).contains(&value))
    {
        return Err((Error::Resource("최대 time step은 1000~200000입니다."),"settings.max_timesteps"));
    }
    if settings.get("feature_subdivisions").is_some_and(|value| value.as_u64().is_none_or(|value| !(1..=8).contains(&value)))
    {
        return Err((Error::Resource("임계 구간의 최소 분할 수는 1~8의 정수여야 합니다."),"settings.feature_subdivisions"));
    }
    if let Some(policy) = settings.get("mesh_policy")
    {
        graded_air(policy,grid,air,[start,stop])?;
    }
    radiation(settings,[start,stop])?;
    field_probe(settings,[start,stop])?;
    if saving
    {
        return Ok(());
    }
    for (id,path) in [("local_mesh","settings.local_mesh"),("via_junctions","settings.via_junctions"),
        ("material_bands","settings.material_bands"),("symmetry_plane","settings.symmetry_plane"),
        ("compute_profile","settings.compute_profile")]
    {
        if settings.get(id).is_some()
        {
            return Err((Error::Unsupported("이 옵션의 네이티브 수치 연구 검사는 아직 연결되지 않았습니다."),path));
        }
    }
    Ok(())
}

fn graded_air(policy: &Value, grid: f64, padding: f64, [start,stop]: [f64;2]) -> std::result::Result<(), SettingsError>
{
    if !fields(policy,&["kind","air_cell_mm","growth_ratio"],&[]) || policy["kind"] != "graded_air"
    {
        return Err((Error::Geometry("mesh_policy는 graded_air와 air_cell_mm/growth_ratio가 필요합니다."),"settings.mesh_policy"));
    }
    let air = policy["air_cell_mm"].as_f64().filter(|value| (grid..=10.).contains(value))
        .ok_or((Error::Geometry("공기 cell은 grid_mm 이상 10 mm 이하여야 합니다."),"settings.mesh_policy.air_cell_mm"))?;
    if policy["growth_ratio"].as_f64().is_none_or(|value| !(1.05..=1.5).contains(&value))
    {
        return Err((Error::Geometry("공기 성장률은 1.05~1.5 범위여야 합니다."),"settings.mesh_policy.growth_ratio"));
    }
    let count = padding / air;
    if (count - count.round_ties_even()).abs() > 1e-10 || count < 12.
    {
        return Err((Error::Geometry("graded air padding은 공기 cell의 정수배이며 최소 12배여야 합니다."),"settings.air_padding_mm"));
    }
    if air > 299_792_458. / (1.5 * (start + stop) / 2.) * 1000. / 10.
    {
        return Err((Error::Geometry("공기 cell은 Gaussian 여기 상한 주파수의 진공 파장/10 이하여야 합니다."),
            "settings.mesh_policy.air_cell_mm"));
    }
    Ok(())
}

fn radiation(settings: &Value, [start,stop]: [f64;2]) -> std::result::Result<(), SettingsError>
{
    let mut frequencies = Vec::new();
    if let Some(radiation) = settings.get("radiation")
    {
        if !radiation.is_object()
        {
            return Err((Error::Schema("방사 설정은 명시적 객체여야 합니다."),"settings.radiation"));
        }
        if !fields(radiation,&["frequency_hz","theta_step_deg","phi_step_deg"],&["box_clearance_mm"])
        {
            return Err((Error::Schema("방사 주파수와 theta/phi 간격이 필요합니다."),"settings.radiation"));
        }
        frequencies = radiation["frequency_hz"].as_array().filter(|rows| (1..=3).contains(&rows.len()))
            .and_then(|rows| rows.iter().map(|row| row.as_f64().filter(|hz| (start..=stop).contains(hz))).collect::<Option<Vec<_>>>())
            .filter(|rows| rows.windows(2).all(|pair| pair[0] < pair[1]))
            .ok_or((Error::Schema("방사 주파수는 해석 대역 안의 증가하는 1~3개 수치여야 합니다."),"settings.radiation.frequency_hz"))?;
        for (key,path) in [("theta_step_deg","settings.radiation.theta_step_deg"),("phi_step_deg","settings.radiation.phi_step_deg")]
        {
            if !matches!(radiation[key].as_u64(),Some(5 | 10 | 15 | 30))
            {
                return Err((Error::Resource("방사 각도 간격은 5/10/15/30 degree를 지원합니다."),path));
            }
        }
        if radiation.get("box_clearance_mm").is_some_and(|value| value.as_f64().is_none_or(|distance| distance <= 0. || distance > 150.))
        {
            return Err((Error::Resource("기록 상자 거리는 명시적 양수이며 150 mm 이하여야 합니다."),"settings.radiation.box_clearance_mm"));
        }
    }
    if let Some(power) = settings.get("power_balance")
    {
        if frequencies.is_empty() || !fields(power,&["max_relative_residual"],&[])
            || power["max_relative_residual"].as_f64().is_none_or(|value| !(1e-4..=0.1).contains(&value))
        {
            return Err((Error::Schema("전체 전력 수지에는 방사 설정과 0.0001~0.1의 명시적 상대 잔차 기준이 필요합니다."),
                "settings.power_balance"));
        }
        let band = &settings["frequency_hz"];
        let direct = |frequency: f64| {
            if let Some(points) = band["points"].as_array()
            {
                return points.iter().any(|point| point.as_f64() == Some(frequency));
            }
            let index = (frequency - start) / (stop - start) * (band["count"].as_u64().expect("검사한 표본 수") - 1) as f64;
            (index - index.round_ties_even()).abs() <= 1e-8
        };
        if !frequencies.into_iter().all(direct)
        {
            return Err((Error::Schema("전체 전력 수지는 보간하지 않는 직접 포트 주파수가 필요합니다."),"settings.radiation.frequency_hz"));
        }
    }
    Ok(())
}

fn field_probe(settings: &Value, [start,stop]: [f64;2]) -> std::result::Result<(), SettingsError>
{
    let Some(probe) = settings.get("field_probe")
    else
    {
        return Ok(());
    };
    const PATH: &str = "settings.field_probe";
    let keys = ["x_mm","y_mm","z_mm"];
    if !fields(probe,&["frequency_hz","x_mm","y_mm","z_mm"],&["magnetic"])
        || probe.get("magnetic").is_some_and(|value| !value.is_boolean())
    {
        return Err((Error::Schema("필드의 주파수, XYZ 범위와 자기장 기록 선택을 확인하십시오."),PATH));
    }
    if probe["frequency_hz"].as_f64().is_none_or(|hz| !(start..=stop).contains(&hz))
    {
        return Err((Error::Schema("필드 기록 주파수는 현재 해석 대역 안에 있어야 합니다."),PATH));
    }
    if keys.into_iter().filter(|key| probe[*key].is_array()).count() < 2
    {
        return Err((Error::Schema("필드는 두 축 범위와 한 단면 좌표 또는 세 축 범위가 필요합니다."),PATH));
    }
    let coordinate = |value: &Value| value.as_f64().filter(|number| (-1e6..=1e6).contains(number));
    for key in keys
    {
        let value = &probe[key];
        if coordinate(value).is_none()
            && !value.as_array().is_some_and(|range| range.len() == 2
                && coordinate(&range[0]).zip(coordinate(&range[1])).is_some_and(|(a,b)| a < b))
        {
            return Err((Error::Schema("필드 기록의 각 축 범위는 유한하고 증가해야 합니다. 단면의 법선축은 좌표 한 값을 입력하십시오."),PATH));
        }
    }
    Ok(())
}
