//! @brief 도체 위치와 방향을 원래 단위·출처를 유지한 채 변환한다.

use super::*;
use crate::project::{design_validation, network_import::quantity::unit_scale};
use std::f64::consts::PI;

pub(super) const MAX_MM: f64 = 1_000_000.0;

pub(super) enum Transform
{
    Rotate {pivot: [f64; 2], angle: f64, sin: f64, cos: f64},
    Mirror {axis: usize, offset: f64},
}

impl Transform
{
    pub(super) fn read(operation: &str, values: &Value) -> Result<Self>
    {
        match operation
        {
            "rotate" =>
            {
                let angle = number(&values["angle_deg"],"angle_deg")?;
                if angle.abs() > 360_000.0
                {
                    return Err(Error::Resource("회전각은 절댓값 360000 deg 이내여야 합니다.").at_field("angle_deg"));
                }
                let pivot = [coordinate(&values["pivot_x_mm"],"pivot_x_mm")?,coordinate(&values["pivot_y_mm"],"pivot_y_mm")?];
                let (sin,cos) = rotation_sin_cos(angle);
                Ok(Self::Rotate {pivot,angle,sin,cos})
            }
            "mirror" =>
            {
                let axis = match values["axis"].as_str()
                {
                    Some("x") => 1,
                    Some("y") => 0,
                    _ => return Err(Error::Schema("미러 축은 수평 x 또는 수직 y여야 합니다.").at_field("axis")),
                };
                Ok(Self::Mirror {axis,offset:coordinate(&values["offset_mm"],"offset_mm")?})
            }
            _ => Err(Error::Unsupported("지원하지 않는 강체 변환입니다.").at_field("operation")),
        }
    }

    /// @brief 원래 형상 종류, 층과 연결은 보존하고 해석형 좌표와 부호 있는 원호를 갱신한다.
    pub(super) fn shape(&self, document: &Value, original: &Value) -> Result<Value>
    {
        let mut row = original.clone();
        visit_points_mut(&mut row,|point| self.point(document,point))?;
        match row["kind"].as_str()
        {
            Some("arc_path") =>
            {
                self.angle(document,&mut row["start_angle"])?;
                if matches!(self, Self::Mirror {..})
                {
                    let sweep = value(document,&row["sweep_angle"],"deg","geometry.sweep_angle")?;
                    update(document,&mut row["sweep_angle"],-sweep,"deg","geometry.sweep_angle")?;
                }
            }
            Some("pad") if row["pad_shape"] == "rectangle" =>
            {
                self.angle(document,&mut row["rotation"])?;
            }
            _ => (),
        }
        Ok(row)
    }

    fn point(&self, document: &Value, row: &mut Value) -> Result<()>
    {
        let [x,y] = point(document,row)?;
        let target = match *self
        {
            Self::Rotate {pivot:[px,py],sin,cos,..} => [px+cos*(x-px)-sin*(y-py),py+sin*(x-px)+cos*(y-py)],
            Self::Mirror {axis,offset} =>
            {
                let mut result = [x,y];
                result[axis] = 2.0*offset-result[axis];
                result
            }
        };
        for (index,next) in target.into_iter().enumerate()
        {
            update(document,&mut row[index],next,"mm","geometry.position")?;
        }
        Ok(())
    }

    fn angle(&self, document: &Value, row: &mut Value) -> Result<()>
    {
        let previous = value(document,row,"deg","geometry.angle")?;
        let target = match *self
        {
            Self::Rotate {angle,..} => previous+angle,
            Self::Mirror {axis:1,..} => -previous,
            Self::Mirror {..} => 180.0-previous,
        };
        update(document,row,target,"deg","geometry.angle")
    }
}

pub(in crate::project) fn visit_points_mut(row: &mut Value, mut visit: impl FnMut(&mut Value) -> Result<()>) -> Result<()>
{
    match row["kind"].as_str()
    {
        Some("line_path") =>
        {
            visit(&mut row["start"])?;
            visit(&mut row["end"])?;
        }
        Some("planar_region") =>
        {
            for point in row["outer"].as_array_mut().into_iter().flatten()
            {
                visit(point)?;
            }
            for ring in row["holes"].as_array_mut().into_iter().flatten()
            {
                for point in ring.as_array_mut().into_iter().flatten()
                {
                    visit(point)?;
                }
            }
        }
        Some("arc_path" | "pad" | "via") => visit(&mut row["center"])?,
        _ => return Err(Error::Unsupported("정밀 변환을 지원하는 도체 형상을 선택하십시오.").at_field("selection_ids")),
    }
    Ok(())
}

pub(super) fn point(document: &Value, source: &Value) -> Result<[f64;2]>
{
    Ok([value(document,&source[0],"mm","geometry.position")?,value(document,&source[1],"mm","geometry.position")?])
}

pub(super) fn number(raw: &Value, field: &'static str) -> Result<f64>
{
    raw.as_f64().filter(|number| number.is_finite())
        .ok_or_else(|| Error::Unit("유한 숫자를 입력하십시오.").at_field(field))
}

pub(super) fn coordinate(raw: &Value, field: &'static str) -> Result<f64>
{
    let result = number(raw,field)?;
    if result.abs() > MAX_MM
    {
        return Err(Error::Resource("정밀 편집의 좌표 상한 1000000 mm를 초과했습니다.").at_field(field));
    }
    Ok(result)
}

pub(super) fn value(document: &Value, raw: &Value, unit: &str, field: &'static str) -> Result<f64>
{
    let dimension = if unit == "mm" { "length" } else { "angle" };
    let scale = unit_scale(unit,dimension).ok_or_else(|| Error::Unit("치수의 표시 단위가 다릅니다.").at_field(field))?;
    let original = design_validation::scalar(document,raw,dimension)?
        .ok_or_else(|| Error::Conflict("미정 수량으로 정밀 편집 후보를 계산할 수 없습니다.").at_field(field))?;
    let result = original/scale;
    if !result.is_finite() || unit == "mm" && result.abs() > MAX_MM
    {
        return Err(Error::Resource("기존 수량이 정밀 편집 범위를 벗어났습니다.").at_field(field));
    }
    Ok(result)
}

/// @brief 입력 정밀도가 실제로 바뀐 리터럴에만 SI 값과 입력 상태를 반영한다.
pub(super) fn update(document: &Value, old: &mut Value, next: f64, unit: &str, field: &'static str) -> Result<()>
{
    if value(document,old,unit,field)? == next
    {
        return Ok(());
    }
    if old.get("parameter_id").is_some()
    {
        return Err(Error::Conflict("매개변수에 연결된 치수는 해당 매개변수에서 편집하십시오.").at_field(field));
    }
    let scale = if unit == "mm" { 0.001 } else { PI/180.0 };
    if !next.is_finite() || unit == "mm" && next.abs() > MAX_MM
    {
        return Err(Error::Resource("변경 수량이 정밀 편집 범위를 벗어났습니다.").at_field(field));
    }
    update_si(old,next*scale);
    Ok(())
}

pub(in crate::project) fn update_si(old: &mut Value, next: f64)
{
    if old["value_si"].as_f64() != Some(next)
    {
        old["value_si"] = json!(next+0.0);
        old["status"] = json!("user_entered");
    }
}

/// @brief 90도 단위 회전은 정확한 계수를 써서 좌표에 수치 잔차를 남기지 않는다.
pub(in crate::project) fn rotation_sin_cos(angle: f64) -> (f64,f64)
{
    let reduced = angle-(angle/360.0).round_ties_even()*360.0;
    match reduced
    {
        0.0 => (0.0,1.0),
        90.0 => (1.0,0.0),
        -90.0 => (-1.0,0.0),
        180.0 | -180.0 => (0.0,-1.0),
        _ =>
        {
            let radians = reduced*(PI/180.0);
            (radians.sin(),radians.cos())
        }
    }
}
