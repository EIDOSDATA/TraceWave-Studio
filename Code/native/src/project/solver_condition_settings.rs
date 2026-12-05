//! @brief 저장할 PCB 해석 설정의 고급 입력 형식과 범위를 검증한다.

use crate::{Error, Result, archive::valid_digest, physical_setup::identity};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

fn fields(value: &Value, fields: &[&str]) -> bool
{
    value.as_object().is_some_and(|value| value.len() == fields.len() && fields.iter().all(|key| value.contains_key(*key)))
}

fn number(value: &Value, min: f64, max: f64) -> Option<f64>
{
    value.as_f64().filter(|value| (min..=max).contains(value))
}

/// @brief 해석 계획을 만들기 전에도 확인할 수 있는 대칭, 접합과 재료 구간의 명시 형식을 검증한다.
pub(super) fn validate_definitions(settings: &Value) -> Result<()>
{
    if let Some(symmetry) = settings.get("symmetry_plane")
    {
        let field = "settings.symmetry_plane";
        if !fields(symmetry,&["axis","position_mm","wall"]) || !matches!(symmetry["axis"].as_str(),Some("x" | "y"))
            || !matches!(symmetry["wall"].as_str(),Some("PEC" | "PMC"))
            || number(&symmetry["position_mm"],-1e6,1e6).is_none()
        {
            return Err(Error::Schema("X 또는 Y축의 유한 대칭면 좌표와 PEC 또는 PMC를 지정하세요.").at_field(field));
        }
        if symmetry["wall"] == "PMC"
        {
            return Err(Error::Unsupported("PMC 반영역의 접선 단일 선 급전은 자기 격자 대칭면에 놓을 수 없습니다. 전체 영역으로 해석하세요.").at_field(field));
        }
        if ["field_probe","radiation","power_balance","mesh_policy","local_mesh"].iter().any(|key| settings.get(*key).is_some())
        {
            return Err(Error::Unsupported("이 대칭 검증은 균일 최대 간격의 단일 급전 S11과 임피던스에 적용됩니다.").at_field(field));
        }
    }
    if let Some(junctions) = settings.get("via_junctions")
    {
        validate_junctions(junctions)?;
    }
    if let Some(bands) = settings.get("material_bands")
    {
        validate_bands(bands)?;
    }
    Ok(())
}

fn validate_junctions(value: &Value) -> Result<()>
{
    let rows = value.as_array().filter(|rows| (1..=64).contains(&rows.len()))
        .ok_or(Error::Schema("비아 접합은 1~64개로 지정하십시오.").at_field("settings.via_junctions"))?;
    let mut used = BTreeSet::new();
    for (index,row) in rows.iter().enumerate()
    {
        let field = format!("settings.via_junctions[{index}]");
        if !fields(row,&["via_id","end","material_id","thickness_mm"])
        {
            return Err(Error::at_path("E_SCHEMA","비아, 상하단, 재료와 접합 두께가 필요합니다.",&field));
        }
        let via = checked_id(&row["via_id"],&format!("{field}.via_id"))?;
        checked_id(&row["material_id"],&format!("{field}.material_id"))?;
        let end = row["end"].as_str().filter(|end| matches!(*end,"lower" | "upper"))
            .ok_or_else(|| Error::at_path("E_SCHEMA","비아의 낮은 z 끝(lower) 또는 높은 z 끝(upper)을 지정하십시오.",&format!("{field}.end")))?;
        if row["thickness_mm"].as_f64().is_none_or(|value| !(0.0002..1000.0).contains(&value))
        {
            return Err(Error::at_path("E_GEOMETRY","유한 접합층은 0.0002 mm 이상이며 배럴 길이보다 얇아야 합니다.",&format!("{field}.thickness_mm")));
        }
        if !used.insert((via,end))
        {
            return Err(Error::at_path("E_CONFLICT","같은 비아 끝의 접합층이 중복됩니다.",&field));
        }
    }
    Ok(())
}

fn validate_bands(value: &Value) -> Result<()>
{
    let rows = value.as_array().filter(|rows| (1..=64).contains(&rows.len()))
        .ok_or(Error::Schema("대역별 물성은 1~64개 구간으로 입력하십시오.").at_field("settings.material_bands"))?;
    let mut intervals = BTreeMap::<_, Vec<(f64,f64)>>::new();
    for (index,row) in rows.iter().enumerate()
    {
        let field = format!("settings.material_bands[{index}]");
        if !fields(row,&["material_id","source_material_id","start_hz","stop_hz"])
        {
            return Err(Error::at_path("E_SCHEMA","대상 재료, 출처 재료, 시작과 끝 주파수가 필요합니다.",&field));
        }
        let material = checked_id(&row["material_id"],&format!("{field}.material_id"))?;
        checked_id(&row["source_material_id"],&format!("{field}.source_material_id"))?;
        let limits = number(&row["start_hz"],1e6,50e9).zip(number(&row["stop_hz"],1e6,50e9)).filter(|(low,high)| low < high);
        let (low,high) = limits.ok_or_else(|| Error::at_path("E_SCHEMA","재료 구간의 시작과 끝은 1 MHz~50 GHz 범위여야 합니다.",&field))?;
        let taken = intervals.entry(material).or_default();
        if taken.iter().any(|&(start,stop)| low < stop && high > start)
        {
            return Err(Error::at_path("E_CONFLICT","같은 대상 재료의 주파수 구간이 겹칩니다.",&field));
        }
        taken.push((low,high));
    }
    Ok(())
}

/// @brief 저장 시 국부 격자의 대상 ID와 명시 구간의 형태를 검사한다.
pub(super) fn validate_local_mesh(value: &Value) -> Result<()>
{
    let rows = value.as_array().filter(|rows| (1..=16).contains(&rows.len()))
        .ok_or(Error::Resource("국부 격자 조건은 1~16개를 지원합니다.").at_field("settings.local_mesh"))?;
    for (index,row) in rows.iter().enumerate()
    {
        let field = format!("settings.local_mesh[{index}]");
        let keys: &[_] = match row["kind"].as_str()
        {
            Some("gap") => &["kind","priority","max_cell_mm","name","bounds_mm"],
            Some("surface_opening") => &["kind","priority","max_cell_mm","object_id","opening_sha256"],
            Some("port" | "via") => &["kind","priority","max_cell_mm","object_id"],
            _ => &[],
        };
        if keys.is_empty() || !fields(row,keys)
        {
            return Err(Error::at_path("E_SCHEMA","국부 격자는 급전, 비아, 표면층 개구 또는 지정한 영역을 대상으로 합니다.",&field));
        }
        if row["priority"].as_u64().is_none_or(|value| value > 100)
        {
            return Err(Error::at_path("E_SCHEMA","국부 격자 우선순위는 0~100의 정수여야 합니다.",&format!("{field}.priority")));
        }
        if row["max_cell_mm"].as_object().is_none_or(|widths| widths.is_empty() || widths.iter().any(|(axis,width)| {
            !matches!(axis.as_str(),"x" | "y" | "z") || number(width,0.001,5.0).is_none()
        }))
        {
            return Err(Error::at_path("E_SCHEMA","한 축 이상에서 목표 최대 셀 폭을 0.001~5 mm로 지정하십시오.",&format!("{field}.max_cell_mm")));
        }
        if row["kind"] == "gap"
        {
            validate_gap(row,&field)?;
        }
        else
        {
            checked_id(&row["object_id"],&format!("{field}.object_id"))?;
            if row["kind"] == "surface_opening" && !row["opening_sha256"].as_str().is_some_and(valid_digest)
            {
                return Err(Error::at_path("E_SCHEMA","원문 개구를 선택한 64자리 SHA-256이 필요합니다.",&format!("{field}.opening_sha256")));
            }
        }
    }
    Ok(())
}

fn validate_gap(row: &Value, field: &str) -> Result<()>
{
    if !row["name"].as_str().is_some_and(|text| valid_name(text,64))
    {
        return Err(Error::at_path("E_SCHEMA","간극 이름은 양끝 공백이나 줄바꿈 없이 입력하십시오.",&format!("{field}.name")));
    }
    if !row["bounds_mm"].as_array().is_some_and(|bounds| bounds.len() == 3 && bounds.iter().all(|interval| {
        interval.as_array().is_some_and(|values| values.len() == 2 && number(&values[0],-1000.0,1000.0)
            .zip(number(&values[1],-1000.0,1000.0)).is_some_and(|(low,high)| low < high))
    }))
    {
        return Err(Error::at_path("E_SCHEMA","간극은 X/Y/Z 각각 시작 좌표가 끝 좌표보다 작은 mm 범위여야 합니다.",&format!("{field}.bounds_mm")));
    }
    Ok(())
}

/// @brief 이름의 유효 길이와 저장할 원문 공백·제어 문자를 검사한다.
pub(super) fn valid_name(text: &str, limit: usize) -> bool
{
    !text.is_empty() && text.trim() == text && text.chars().count() <= limit && text.chars().all(|value| value >= ' ')
}

fn checked_id(value: &Value, path: &str) -> Result<Uuid>
{
    identity(value).map_err(|_| Error::at_path("E_SCHEMA","정규 UUID가 필요합니다.",path))
}

/// @brief 원래 계산 유형을 보존하되 지원 유형, 스레드와 손실 기록의 동반 여부를 검사한다.
pub(super) fn validate_compute(settings: &Value) -> Result<()>
{
    let Some(profile) = settings.get("compute_profile") else
    {
        return Ok(());
    };
    let field = "settings.compute_profile";
    if !fields(profile,&["kind","num_threads"]) || !profile["kind"].is_string()
        || !profile["num_threads"].as_u64().is_some_and(|value| (1..=8).contains(&value))
    {
        return Err(Error::Resource("지원하는 계산 profile과 1~8개 스레드를 명시하십시오.").at_field(field));
    }
    if profile["kind"] != "tuning_refinement/0.1"
        && (!matches!(profile["kind"].as_str(),Some("loss_refinement/0.1" | "loss_refinement_deep/0.1"))
            || settings.get("power_balance").is_none())
    {
        return Err(Error::Resource("손실 정밀 연구에는 지원하는 profile과 독립 손실 기록을 명시하십시오.").at_field(field));
    }
    Ok(())
}
