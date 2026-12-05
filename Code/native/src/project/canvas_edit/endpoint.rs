//! @brief 선과 원호의 직접 끝점 편집에서 반대쪽 좌표와 원래 수량을 유지한다.

use super::{point,quantity};
use crate::project::{design_validation::scalar,network_import::quantity::unit_scale,precision::transform::update_si};
use crate::{Error,Result};
use serde_json::Value;
use std::f64::consts::TAU;

const MIN_LINE: f64 = 1e-9;
const MIN_SWEEP: f64 = 1e-10;

fn number(document: &Value, raw: &Value, dimension: &str, unit: &str, field: &'static str) -> Result<f64>
{
    let scale = unit_scale(unit,dimension).ok_or(Error::Unit("원래 수량의 단위를 확인하십시오.").at_field(field))?;
    let value = scalar(document,raw,dimension)?.ok_or(Error::Geometry("미정 수량으로 끝점을 편집할 수 없습니다.").at_field(field))?/scale;
    if !value.is_finite() || dimension == "length" && value.abs() > 1e9
    {
        return Err(Error::Geometry("2D 표시 profile의 좌표 범위를 벗어났습니다.").at_field(field));
    }
    Ok(value)
}

fn coordinates(document: &Value, raw: &Value, field: &'static str) -> Result<[f64;2]>
{
    Ok([number(document,&raw[0],"length","mm",field)?,number(document,&raw[1],"length","mm",field)?])
}

fn finite(raw: &Value) -> bool
{
    raw.get("parameter_id").is_none() && raw["value_si"].is_number()
}

fn writable(row: &Value, end: &str) -> bool
{
    if row["kind"] == "line_path"
    {
        return finite(&row[end][0]) && finite(&row[end][1]);
    }
    finite(&row["sweep_angle"]) && (end == "end" || finite(&row["start_angle"]))
}

fn remainder(value: f64) -> f64
{
    let mut reduced = value%360.0;
    if reduced.abs() > 180.0 || reduced.abs() == 180.0 && (value/360.0).trunc()%2.0 != 0.0
    {
        reduced -= 360.0f64.copysign(reduced);
    }
    reduced
}

fn arc(document: &Value, row: &mut Value, end: &str, target: [f64;2]) -> Result<()>
{
    let [cx,cy] = coordinates(document,&row["center"],"geometry.center")?;
    number(document,&row["radius"],"length","mm","geometry.radius")?;
    let [dx,dy] = [target[0]-cx,target[1]-cy];
    if dx.hypot(dy) <= MIN_LINE
    {
        return Err(Error::Geometry("원호 중심과 다른 끝 방향을 선택하십시오.").at_field("values.point"));
    }
    let start = number(document,&row["start_angle"],"angle","deg","geometry.start_angle")?;
    let sweep = number(document,&row["sweep_angle"],"angle","deg","geometry.sweep_angle")?;
    let mut phase = start.rem_euclid(360.0);
    let mut stop = (phase+sweep).rem_euclid(360.0);
    let direction = dy.atan2(dx).to_degrees();
    let old = if end == "start"
    {
        phase
    }
    else
    {
        stop
    };
    if remainder(direction-old).abs() <= MIN_SWEEP
    {
        return Ok(());
    }
    if end == "start"
    {
        let next = serde_json::json!(start+remainder(direction-phase));
        let updated = quantity(&next,"deg","geometry.start_angle",false)?;
        let actual = number(document,&updated,"angle","deg","geometry.start_angle")?.rem_euclid(360.0);
        if remainder(actual-direction).abs() > MIN_SWEEP
        {
            return Err(Error::Unit("원래 시작각의 표현 정밀도로 새 방향을 보존할 수 없습니다.").at_field("values.point"));
        }
        update_si(&mut row["start_angle"],updated["value_si"].as_f64().unwrap_or_default());
        phase = actual;
    }
    else
    {
        stop = direction;
    }
    let ccw = (stop-phase).rem_euclid(360.0);
    if ccw <= MIN_SWEEP || ccw >= 360.0-MIN_SWEEP
    {
        return Err(Error::Geometry("원호의 양 끝 방향은 서로 달라야 합니다.").at_field("values.point"));
    }
    let updated = if sweep > 0.0
    {
        ccw
    }
    else
    {
        ccw-360.0
    };
    update_si(&mut row["sweep_angle"],updated*(TAU/360.0));
    Ok(())
}

/// @brief 선택한 끝의 실제 좌표를 읽는다.
pub(super) fn located(document: &Value, row: &Value, end: &str) -> Result<[f64;2]>
{
    if row["kind"] == "line_path"
    {
        return coordinates(document,&row[end],"geometry.endpoint");
    }
    let [cx,cy] = coordinates(document,&row["center"],"geometry.center")?;
    let radius = number(document,&row["radius"],"length","mm","geometry.radius")?;
    let mut angle = number(document,&row["start_angle"],"angle","rad","geometry.start_angle")?;
    if end == "end"
    {
        angle += number(document,&row["sweep_angle"],"angle","rad","geometry.sweep_angle")?;
    }
    let (sin,cos) = angle.sin_cos();
    Ok([cx+radius*cos,cy+radius*sin])
}

/// @brief 선택 도체를 복제해 접수한 길이 또는 방향만 변경한다.
pub(super) fn moved(document: &Value, original: &Value, end: &Value, input: &Value) -> Result<Value>
{
    if !matches!(original["kind"].as_str(),Some("line_path" | "arc_path"))
    {
        return Err(Error::Unsupported("선과 원호의 끝점만 직접 편집할 수 있습니다.").at_field("values.id"));
    }
    let end = end.as_str().filter(|&value| matches!(value,"start" | "end"))
        .ok_or(Error::Schema("시작점 또는 끝점을 선택하십시오.").at_field("values.endpoint"))?;
    if !writable(original,end)
    {
        return Err(Error::Conflict("매개변수에 연결되었거나 미정인 끝점은 속성에서 편집하십시오.").at_field("values.endpoint"));
    }
    let mut geometry = original.clone();
    let quantities = point(input,"values.point")?;
    let target = coordinates(document,&quantities,"values.point")?;
    if original["kind"] == "arc_path"
    {
        arc(document,&mut geometry,end,target)?;
    }
    else
    {
        let other = if end == "start"
        {
            "end"
        }
        else
        {
            "start"
        };
        let fixed = coordinates(document,&geometry[other],"geometry.endpoint")?;
        let old = coordinates(document,&geometry[end],"geometry.endpoint")?;
        if (target[0]-fixed[0]).hypot(target[1]-fixed[1]) <= MIN_LINE
        {
            return Err(Error::Geometry("선의 양 끝점은 서로 달라야 합니다.").at_field("values.point"));
        }
        for (index,previous) in old.into_iter().enumerate()
        {
            if input[index].as_f64() != Some(previous)
            {
                update_si(&mut geometry[end][index],quantities[index]["value_si"].as_f64().unwrap_or_default());
            }
        }
    }
    if geometry == *original
    {
        return Err(Error::Conflict("끝점이 바뀌지 않았습니다.").at_field("values.point"));
    }
    Ok(geometry)
}
