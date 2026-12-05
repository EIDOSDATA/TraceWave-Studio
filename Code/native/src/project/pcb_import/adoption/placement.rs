//! @brief 독립 KiCad 풋프린트의 기존 배치와 사용자 재배치를 원래 단위로 표현한다.

use super::model;
use super::*;
use crate::project::network_import::quantity::normalized_input;
use crate::project::pcb_import::manufacturing::{Point,angle_remainder};

pub(super) struct Placement
{
    pub record: Value,
    motion: Option<Motion>,
}

pub(in crate::project) struct Motion
{
    previous: Point,
    destination: Point,
    previous_angle: f64,
    final_angle: f64,
    flip: bool,
}

impl Motion
{
    /// @brief 원래 배치의 역변환과 새 배치의 회전 및 반사를 정의한다.
    pub(in crate::project) fn new(previous: Point, destination: Point, previous_angle: f64, final_angle: f64, flip: bool) -> Self
    {
        Self {previous,destination,previous_angle,final_angle,flip}
    }

    /// @brief 원래 위치의 실제 좌표를 새 배치에 한 번만 대응한다.
    pub(in crate::project) fn transform_point(&self, original: Point) -> Result<Point>
    {
        let [x,y] = [original[0]-self.previous[0],original[1]-self.previous[1]];
        let (sin,cos) = sin_cos(-self.previous_angle);
        let (s,c) = sin_cos(self.final_angle);
        let sign = if self.flip {-1.0} else {1.0};
        let (local_x,local_y) = (sign*(cos*x-sin*y),sin*x+cos*y);
        let destination = [self.destination[0]+c*local_x-s*local_y,self.destination[1]+s*local_x+c*local_y];
        if destination.iter().any(|value| !value.is_finite() || value.abs() > 1e6)
        {
            return Err(Error::Resource("풋프린트 배치가 좌표 상한을 초과했습니다."));
        }
        Ok(destination)
    }

    /// @brief 면 반전과 원래 회전을 반영해 방향각을 산출한다.
    pub(in crate::project) fn transform_angle(&self, original: f64) -> f64
    {
        let local = original-self.previous_angle;
        self.final_angle+if self.flip {180.0-local} else {local}
    }
}

impl Placement
{
    /// @brief 단독 풋프린트에 대해서만 원본 피벗부터 새 좌표계의 강체 변환을 준비한다.
    pub(super) fn read(data: &Value, requested: Option<&Value>, reference: &str) -> Result<Self>
    {
        let previous = model::read_point(&data["origin_mm"])?;
        let previous_angle = model::number(&data["rotation_deg"])?;
        let previous_side = side(&data["side"])?;
        let Some(requested) = requested else
        {
            return Ok(Self {record:json!({"origin":model::point(previous,reference),
                "rotation":model::angle(previous_angle,reference),"side":previous_side}),motion:None});
        };
        if !fields(requested,&["origin","rotation","side"])
            || requested["origin"].as_array().is_none_or(|origin| origin.len() != 2)
        {
            return Err(Error::Schema("단독 풋프린트의 원점·회전·배치 면을 명시하십시오."));
        }
        let x = normalized_input(&requested["origin"][0],"length")?;
        let y = normalized_input(&requested["origin"][1],"length")?;
        let angle = normalized_input(&requested["rotation"],"angle")?;
        let destination = [read_quantity(&x)?*1000.0,read_quantity(&y)?*1000.0];
        let final_angle = read_quantity(&angle)?.to_degrees();
        if !final_angle.is_finite() || destination.iter().any(|value| !value.is_finite() || value.abs() > 1e6)
        {
            return Err(Error::Resource("풋프린트 재배치의 원점 또는 회전이 표현 범위를 벗어났습니다."));
        }
        let new_side = side(&requested["side"])?;
        Ok(Self {record:json!({"origin":[x,y],"rotation":angle,"side":new_side}),motion:Some(Motion::new(previous,destination,previous_angle,final_angle,previous_side != new_side))})
    }

    pub(super) fn flip(&self) -> bool
    {
        self.motion.as_ref().is_some_and(|motion| motion.flip)
    }

    pub(super) fn point(&self, original: Point, reference: &str) -> Result<Value>
    {
        let Some(motion) = &self.motion else
        {
            return Ok(model::point(original,reference));
        };
        let destination = motion.transform_point(original)?;
        let positions = original.into_iter().zip(destination).map(|(old,new)| {
            changed(model::length(old,reference),model::length(new,reference))
        }).collect::<Vec<_>>();
        Ok(json!(positions))
    }

    pub(super) fn angle(&self, original: f64, reference: &str) -> Value
    {
        let updated = self.motion.as_ref().map_or(original,|motion| motion.transform_angle(original));
        changed(model::angle(original,reference),model::angle(updated,reference))
    }

    pub(super) fn sweep(&self, original: f64, reference: &str) -> Value
    {
        changed(model::angle(original,reference),model::angle(if self.flip() {-original} else {original},reference))
    }
}

fn changed(old: Value, mut new: Value) -> Value
{
    if old["value_si"] == new["value_si"]
    {
        return old;
    }
    new["status"] = json!("user_entered");
    new
}

fn sin_cos(angle: f64) -> (f64,f64)
{
    match angle_remainder(angle)
    {
        0.0 => (0.0,1.0),
        90.0 => (1.0,0.0),
        -90.0 => (-1.0,0.0),
        180.0 | -180.0 => (0.0,-1.0),
        reduced => reduced.to_radians().sin_cos(),
    }
}

fn read_quantity(value: &Value) -> Result<f64>
{
    value["value_si"].as_f64().ok_or(Error::Schema("풋프린트 배치 수량을 명시하십시오."))
}

fn side(value: &Value) -> Result<&'static str>
{
    match value.as_str()
    {
        Some("top") => Ok("top"),
        Some("bottom") => Ok("bottom"),
        _ => Err(Error::Conflict("풋프린트 배치에는 이전·새 배치 면이 필요합니다.")),
    }
}
