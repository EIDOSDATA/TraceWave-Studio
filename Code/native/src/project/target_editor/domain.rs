//! @brief 저장 대상의 주파수, 기준면, 판정·관측 원본과 역명령을 검증한다.

use super::{MAX_SAMPLES,MAX_TARGETS,REMOVE,SET,exact,rows,text,uuid};
use super::fields::{COMPONENTS,METRICS,OBSERVATION};
use crate::project::{design_edit,network_import::quantity::unit_scale,parameter_edit};
use crate::{Error,Result};
use serde_json::{Value,json};
use std::collections::BTreeSet;
use uuid::Uuid;

fn literal(raw: &Value, dimension: &str, key: &str, allow_missing: bool) -> Result<Option<f64>>
{
    if raw.get("parameter_id").is_some()
    {
        return Err(Error::at_path("E_UNSUPPORTED","목표 입력은 현재 literal 수량만 지원합니다.",key));
    }
    if !exact(raw,&["value_si","dimension","display_unit","status","source_refs"],&[])
        || raw["dimension"] != dimension || raw["display_unit"].as_str().and_then(|unit| unit_scale(unit,dimension)).is_none()
    {
        return Err(Error::at_path("E_UNIT","목표 입력의 차원과 표시 단위를 확인하세요.",key));
    }
    design_edit::validate_strings(&raw["source_refs"],key)?;
    if raw["value_si"].is_null()
    {
        if allow_missing && raw["status"] == "missing"
        {
            return Ok(None);
        }
        return Err(Error::at_path("E_SCHEMA","목표에 필요한 명시적 값 또는 허용된 미정 상태가 필요합니다.",key));
    }
    if !matches!(raw["status"].as_str(),Some("user_entered" | "source_default" | "estimated"))
    {
        return Err(Error::at_path("E_SCHEMA","목표 수량의 입력 상태를 확인하세요.",key));
    }
    let value = raw["value_si"].as_f64().filter(|value| *value > 0.0 && value.is_finite())
        .ok_or_else(|| Error::at_path("E_SCHEMA","주파수와 기준 임피던스는 양수여야 합니다.",key))?;
    Ok(Some(value))
}

fn band(target: &Value) -> Result<[f64;2]>
{
    band_with_sample_index(target, &mut None)
}

/// @brief 표본별 양수·대역·순서 검사를 수행하고 다음 표본과 비교할 주파수를 반환한다.
fn explicit_frequency(point: &Value, previous: f64, start: f64, end: f64) -> Result<f64>
{
    let value = literal(point, "frequency", "sampling.explicit", false)?.unwrap_or_default();
    if value <= previous || !(start..=end).contains(&value)
    {
        return Err(Error::Schema("명시적 주파수는 대역 안에서 중복 없이 증가해야 합니다.").at_field("sampling.explicit"));
    }
    Ok(value)
}

/// @brief 대역 자체의 오류와 개별 표본 오류를 구별하되 공개 진단의 경로는 유지한다.
pub(super) fn band_with_sample_index(target: &Value, failed: &mut Option<usize>) -> Result<[f64; 2]>
{
    let band = &target["band"];
    if !exact(band,&["start","end","reference","sampling"],&[])
    {
        return Err(Error::Schema("목표 대역의 원래 필드가 다릅니다.").at_field("band"));
    }
    let start = literal(&band["start"],"frequency","band.start.value",false)?.unwrap_or_default();
    let end = literal(&band["end"],"frequency","band.end.value",false)?.unwrap_or_default();
    if start >= end
    {
        return Err(Error::Schema("목표 대역의 끝은 시작보다 커야 합니다.").at_field("band"));
    }
    if literal(&band["reference"],"frequency","band.reference.value",true)?.is_some_and(|value| !(start..=end).contains(&value))
    {
        return Err(Error::Schema("기준 주파수는 목표 대역 안에 있어야 합니다.").at_field("band.reference.value"));
    }
    let sampling = &band["sampling"];
    match sampling["kind"].as_str()
    {
        Some("linear") =>
        {
            if !exact(sampling,&["kind","count"],&[]) || sampling["count"].as_u64().is_none_or(|value| !(2..=MAX_SAMPLES as u64).contains(&value))
            {
                return Err(Error::Resource("양끝을 포함한 표본 수는 2~1001 정수여야 합니다.").at_field("sampling.count"));
            }
        }
        Some("explicit") =>
        {
            let points = sampling["frequencies"].as_array().filter(|rows| (1..=MAX_SAMPLES).contains(&rows.len()))
                .filter(|_| exact(sampling,&["kind","frequencies"],&[]))
                .ok_or(Error::Resource("명시적 주파수 표본은 1~1001개여야 합니다.").at_field("sampling.explicit"))?;
            let mut previous = 0.0;
            for (index, point) in points.iter().enumerate()
            {
                previous = explicit_frequency(point, previous, start, end).inspect_err(|_|
                {
                    *failed = Some(index);
                })?;
            }
        }
        _ => return Err(Error::Unsupported("목표 샘플링은 linear 또는 explicit을 지원합니다.").at_field("sampling.kind")),
    }
    Ok([start,end])
}

/// @brief 목표의 대역과 직접 주파수를 해석 조건에 쓰이는 Hz 표현으로 읽는다.
pub(in crate::project) fn solver_band(target: &Value) -> Result<Value>
{
    let [start,stop] = band(target)?;
    let sampling = &target["band"]["sampling"];
    if sampling["kind"] == "linear"
    {
        return Ok(json!({"start":start,"stop":stop,"count":sampling["count"]}));
    }
    let points: Vec<_> = rows(&sampling["frequencies"]).iter().map(|point| &point["value_si"]).collect();
    Ok(json!({"start":start,"stop":stop,"count":points.len(),"points":points}))
}

fn observation(target: &Value, [start,end]: [f64;2]) -> Result<()>
{
    let Some(point) = target.get("observation")
    else
    {
        return Ok(());
    };
    let keys = OBSERVATION.iter().map(|(name,_)| *name).collect::<Vec<_>>();
    if !exact(point,&keys,&[])
    {
        return Err(Error::Schema("목표 관측의 원래 필드가 다릅니다.").at_field("observation"));
    }
    if !point["frequency"].is_null() &&
        literal(&point["frequency"],"frequency","observation.frequency",false)?.is_none_or(|value| !(start..=end).contains(&value))
    {
        return Err(Error::Schema("관측 주파수는 목표 대역 안이어야 합니다.").at_field("observation.frequency"));
    }
    for key in ["theta_deg","phi_deg","minimum_gain_dbi"]
    {
        if point[key].is_null()
        {
            continue;
        }
        let path = format!("observation.{key}");
        let value = point[key].as_f64().filter(|value| value.is_finite())
            .ok_or_else(|| Error::at_path("E_SCHEMA","유한한 관측 값을 입력하십시오.",&path))?;
        if key == "theta_deg" && !(0.0..=180.0).contains(&value) || key == "phi_deg" && !(0.0..360.0).contains(&value)
        {
            return Err(Error::at_path("E_SCHEMA","theta는 0~180 deg, phi는 0 이상 360 deg 미만이어야 합니다.",&path));
        }
    }
    if !point["polarization"].is_null() && !COMPONENTS.iter().any(|(name,_)| point["polarization"] == *name)
    {
        return Err(Error::Schema("명시 편파 성분을 선택하십시오.").at_field("observation.polarization"));
    }
    Ok(())
}

fn criteria(raw: &Value) -> Result<()>
{
    let rows = raw.as_array().filter(|rows| rows.len() <= METRICS.len())
        .ok_or(Error::Resource("지원하는 지표별로 최대 한 개의 목표 한계를 지정하십시오.").at_field("criteria"))?;
    let mut seen = BTreeSet::new();
    for row in rows
    {
        if !exact(row,&["metric","operator","limit"],&[]) || !exact(&row["limit"],&["value","unit","status","source_refs"],&[])
        {
            return Err(Error::Schema("목표 지표와 한계의 필드를 확인하세요.").at_field("criteria"));
        }
        let metric = METRICS.iter().find(|metric| row["metric"] == metric.name)
            .ok_or(Error::Unsupported("저장 profile에서 지원하지 않는 목표 지표입니다.").at_field("criteria"))?;
        let key = format!("criteria.{}.value",metric.name);
        if !seen.insert(metric.name)
        {
            return Err(Error::at_path("E_CONFLICT","동일 대역의 목표 지표가 중복됩니다.",&key));
        }
        let limit = &row["limit"];
        design_edit::validate_strings(&limit["source_refs"],&key)?;
        if row["operator"] != metric.operator
        {
            return Err(Error::at_path("E_SCHEMA","지표의 통과 연산자가 다릅니다.",&key));
        }
        if limit["unit"] != metric.unit
        {
            return Err(Error::at_path("E_UNIT","지표 한계의 단위가 다릅니다.",&key));
        }
        if limit["status"] == "missing" && limit["value"].is_null()
        {
            continue;
        }
        if !matches!(limit["status"].as_str(),Some("user_entered" | "source_default" | "estimated"))
        {
            return Err(Error::at_path("E_SCHEMA","목표 한계의 입력 상태와 값이 다릅니다.",&key));
        }
        let value = limit["value"].as_f64().filter(|value| value.is_finite())
            .ok_or_else(|| Error::at_path("E_SCHEMA","목표 한계는 유한 float64 또는 미정이어야 합니다.",&key))?;
        if value > metric.maximum || metric.minimum.is_some_and(|minimum| value < minimum)
        {
            return Err(Error::at_path("E_SCHEMA","목표 한계가 지표의 허용 범위를 벗어났습니다.",&key));
        }
    }
    Ok(())
}

fn validate(document: &Value, target: &Value) -> Result<()>
{
    if !exact(target,&["id","name","physical_mode","band","port_id","reference_impedance","criteria","source_refs"],
        &["constraints","reference_plane","observation"])
    {
        return Err(Error::Schema("목표 저장 원본의 필드가 다릅니다.").at_field("values"));
    }
    text(&target["name"],"name",256)?;
    design_edit::validate_strings(&target["source_refs"],"source_refs")?;
    if target["physical_mode"] != "radiating_rf"
    {
        return Err(Error::Unsupported("현재 목표 저장은 radiating_rf 모드만 지원합니다.").at_field("physical_mode"));
    }
    let range = band(target)?;
    observation(target,range)?;
    if let Some(name) = target.get("reference_plane")
    {
        if text(name,"reference_plane",256)?.chars().any(|char| char < '\u{20}')
        {
            return Err(Error::Schema("기준면 이름에 제어 문자를 사용할 수 없습니다.").at_field("reference_plane"));
        }
    }
    if !target["port_id"].is_null()
    {
        uuid(&target["port_id"],"port_id")?;
        if rows(&document["ports"]).iter().all(|row| row["id"] != target["port_id"])
        {
            return Err(Error::Conflict("목표가 참조한 포트가 없습니다.").at_field("port_id"));
        }
    }
    literal(&target["reference_impedance"],"impedance","reference_impedance.value",true)?;
    criteria(&target["criteria"])?;
    if let Some(constraints) = target.get("constraints")
    {
        design_edit::target::validate(document,&mut constraints.clone(),"constraints")?;
    }
    Ok(())
}

/// @brief 저장된 목표에서 개정별 식별자만 제외하고 역명령과 영수증이 같은 원문을 대조한다.
pub(super) fn without_revision(row: &Value) -> Result<Value>
{
    let mut target = row.clone();
    target.as_object_mut().ok_or(Error::Integrity("목표 저장 원본의 형식이 다릅니다."))?.remove("revision_id");
    Ok(target)
}

pub(super) struct Change
{
    pub(super) id: Uuid,
    pub(super) document: Value,
    pub(super) inverse: Value,
}

/// @brief 원래 목표의 독립 개정과 사용자 출처를 유지하는 원자 변경 및 역명령을 만든다.
pub(super) fn change(before: &Value, command: &Value, revision: Option<Uuid>) -> Result<Change>
{
    let kind = command["type"].as_str().unwrap_or_default();
    let payload = &command["payload"];
    let id = match kind
    {
        SET if exact(payload,&["target"],&[]) => uuid(&payload["target"]["id"],"target_id")?,
        REMOVE if exact(payload,&["id"],&[]) => uuid(&payload["id"],"target_id")?,
        _ => return Err(Error::Schema("목표 편집의 보존 명령 형식이 다릅니다.")),
    };
    let key = id.to_string();
    let original = rows(&before["targets"]).iter().find(|row| row["id"] == key);
    let mut document = before.clone();
    document["schema_version"] = json!("rfad.project/0.6");
    let mut next = rows(&before["targets"]).iter().filter(|row| row["id"] != key).cloned().collect::<Vec<_>>();
    if kind == SET
    {
        let mut target = payload["target"].clone();
        validate(before,&target)?;
        if original.is_none() && (parameter_edit::occupied(before,&key) || before["parameters"].get(&key).is_some())
        {
            return Err(Error::Conflict("목표 또는 목표 개정 UUID가 다른 식별자와 충돌합니다.").at_field("target_id"));
        }
        target["revision_id"] = json!(revision.unwrap_or_else(Uuid::new_v4));
        next.push(target);
    }
    else if original.is_none()
    {
        return Err(Error::Conflict("제거할 목표가 없습니다.").at_field("target_id"));
    }
    if next.len() > MAX_TARGETS
    {
        return Err(Error::Resource("목표 목록은 최대 32개여야 합니다.").at_field("targets"));
    }
    next.sort_by(|left,right| left["id"].as_str().cmp(&right["id"].as_str()));
    document["targets"] = json!(next);
    let inverse = if let Some(original) = original
    {
        json!({"type":SET,"payload":{"target":without_revision(original)?}})
    }
    else
    {
        json!({"type":REMOVE,"payload":{"id":id}})
    };
    Ok(Change {id,document,inverse})
}

/// @brief 저장된 역명령은 실제 개정의 목표 UUID를 사용해 원래 바이트와 대조한다.
pub(super) fn replay(before: &Value, command: &Value, expected: &Value) -> Result<Value>
{
    let revision = if command["type"] == SET
    {
        let id = &command["payload"]["target"]["id"];
        let value = rows(&expected["targets"]).iter().find(|target| target["id"] == *id)
            .ok_or(Error::Integrity("보존한 목표의 개정이 없습니다."))?;
        Some(uuid(&value["revision_id"],"target.revision_id")?)
    }
    else
    {
        None
    };
    Ok(change(before,command,revision)?.document)
}
