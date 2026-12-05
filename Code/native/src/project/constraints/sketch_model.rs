//! @brief 보존된 스케치의 수량과 기준점을 현재 기판 개정에서 평가한다.

use super::{TOLERANCE, find, number, point, rows, subtraction};
use crate::{Error, Result};
use serde_json::Value;
use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, TAU};

pub(super) struct Model<'a>
{
    document: &'a Value,
    overrides: BTreeMap<String,Shape>,
}

#[derive(Clone, Copy)]
pub(super) enum Shape
{
    Line { start: [f64; 2], end: [f64; 2] },
    Arc { center: [f64; 2], radius: f64, start: f64, sweep: f64 },
    Pad { center: [f64; 2], rotation: Option<f64> },
}

impl<'a> Model<'a>
{
    pub(super) fn new(document: &'a Value) -> Self
    {
        Self {document,overrides:BTreeMap::new()}
    }

    pub(super) fn shape(&self, id: &Value) -> Result<Shape>
    {
        if let Some(shape) = id.as_str().and_then(|id| self.overrides.get(id))
        {
            return Ok(*shape);
        }
        let row = self.source(id)?;
        let point_at = |field: &str| point(self.document, &row[field]);
        match row["kind"].as_str()
        {
            Some("line_path") =>
            {
                let start = point_at("start")?;
                let end = point_at("end")?;
                if distance(start, end) <= TOLERANCE
                {
                    return Err(Error::Conflict("길이가 0인 선의 자유도를 계산할 수 없습니다.").at_field("selection_ids"));
                }
                Ok(Shape::Line { start, end })
            }
            Some("arc_path") =>
            {
                let radius = number(self.document, &row["radius"], "length")?;
                let sweep = number(self.document, &row["sweep_angle"], "angle")?;
                if radius <= TOLERANCE || sweep.abs() <= TOLERANCE
                {
                    return Err(Error::Conflict("반경과 회전량이 유효한 원호가 필요합니다.").at_field("selection_ids"));
                }
                Ok(Shape::Arc { center: point_at("center")?, radius, start: number(self.document, &row["start_angle"], "angle")?, sweep })
            }
            Some("pad") =>
            {
                let rotation = if row["pad_shape"] == "circle" { None }
                    else { Some(number(self.document, &row["rotation"], "angle")?) };
                Ok(Shape::Pad { center: point_at("center")?, rotation })
            }
            _ => Err(selection()),
        }
    }

    /// @brief 중심 차분과 구동 치수 풀이에서만 좌표의 작업 사본을 갱신한다.
    pub(super) fn set_shape(&mut self, id: &Value, shape: Shape)
    {
        if let Some(id) = id.as_str()
        {
            self.overrides.insert(id.to_owned(),shape);
        }
    }

    pub(super) fn set_field(&mut self, id: &Value, field: &str, value: f64) -> Result<()>
    {
        let mut shape = self.shape(id)?;
        *shape.field_mut(field)? = value;
        self.set_shape(id,shape);
        Ok(())
    }

    pub(super) fn source(&self, id: &Value) -> Result<&Value>
    {
        let board = &self.document["board"];
        find(self.document, "geometry", id).filter(|row| !board.is_null() && row["frame_id"] == board["frame_id"])
            .ok_or_else(selection)
    }

    pub(super) fn location(&self, anchor: &Value) -> Result<[f64; 2]>
    {
        self.shape(&anchor["id"])?.location(&anchor["point"])
    }

    pub(super) fn contact(&self, constraint: &Value, reference: &Value, shape: Shape) -> Result<f64>
    {
        let end = constraint["end"].as_str().unwrap_or_default();
        let field = match end
        {
            "start" => "reference_geometry_id",
            "stop" => "positive_geometry_id",
            _ => return Err(Error::Schema("급전의 기준단 또는 신호단을 선택하세요.").at_field("constraints")),
        };
        let id = &reference["id"];
        let port = find(self.document, "ports", &constraint["port_id"]).filter(|port| port[field] == *id)
            .filter(|port| port.get("excitation_box").is_some())
            .ok_or(Error::Conflict("보존할 급전 단자가 변경되었거나 미정입니다.").at_field("constraints"))?;
        let ends = &port["excitation_box"];
        let z = number(self.document, &ends["start"][2], "length")?;
        let other_z = number(self.document, &ends["stop"][2], "length")?;
        let source = self.source(id)?;
        if (z - other_z).abs() > TOLERANCE || (z - self.contact_surface(&source["layer_id"])?).abs() > TOLERANCE
        {
            return Err(Error::Conflict("보존할 급전이 실제 평면 도체 높이와 다릅니다.").at_field("constraints"));
        }
        let position = point(self.document, &ends[end])?;
        let line_width = || number(self.document, &source["width"], "length");
        match shape
        {
            Shape::Line {start, end} =>
            {
                let delta = subtraction(end, start);
                let offset = subtraction(position, start);
                let position = (dot(delta, offset) / dot(delta, delta)).clamp(0.0, 1.0);
                Ok((offset[0] - position * delta[0]).hypot(offset[1] - position * delta[1]) - line_width()? / 2.0)
            }
            Shape::Arc {center, radius, start, sweep} =>
            {
                let [x, y] = subtraction(position, center);
                let angle = ((y.atan2(x) - start) * sweep.signum()).rem_euclid(TAU);
                let centerline = if angle <= sweep.abs() { (x.hypot(y) - radius).abs() } else {
                    distance(position, polar(center, radius, start)).min(distance(position, polar(center, radius, start + sweep)))
                };
                Ok(centerline - line_width()? / 2.0)
            }
            Shape::Pad {center, rotation} =>
            {
                let [width, height] = point(self.document, &source["size"])?;
                let [x, y] = subtraction(position, center);
                if let Some(angle) = rotation
                {
                    let (sin, cos) = angle.sin_cos();
                    Ok(((x * cos + y * sin).abs() - width / 2.0).max((-x * sin + y * cos).abs() - height / 2.0))
                }
                else
                {
                    Ok(x.hypot(y) - width / 2.0)
                }
            }
        }
    }

    pub(super) fn contact_surface(&self, id: &Value) -> Result<f64>
    {
        let level = |row: &Value| -> Result<[f64; 2]> {
            let lower = number(self.document, &row["z_min"], "length")?;
            Ok([lower, lower + number(self.document, &row["thickness"], "length")?])
        };
        let layer = find(self.document, "stackup", id).ok_or(Error::Schema("급전 도체층이 없습니다.").at_field("constraints"))?;
        let [lower, upper] = level(layer)?;
        let mut contacts = Vec::new();
        for dielectric in rows(&self.document["stackup"]).iter().filter(|row| row["role"] == "dielectric")
        {
            let [a, b] = level(dielectric)?;
            if close(lower, b)
            {
                contacts.push(lower);
            }
            if close(upper, a)
            {
                contacts.push(a);
            }
        }
        let [surface] = contacts.as_slice() else
        {
            return Err(Error::Conflict("외측 동박과 맞닿는 유전체 경계가 하나 필요합니다.").at_field("constraints"));
        };
        Ok(*surface)
    }
}

impl Shape
{
    pub(super) fn location(self, point: &Value) -> Result<[f64; 2]>
    {
        match (self, point.as_str())
        {
            (Self::Line {start, ..}, Some("start")) => Ok(start),
            (Self::Line {end, ..}, Some("end")) => Ok(end),
            (Self::Arc {center, ..} | Self::Pad {center, ..}, Some("center")) => Ok(center),
            (Self::Arc {center, radius, start, ..}, Some("start")) => Ok(polar(center, radius, start)),
            (Self::Arc {center, radius, start, sweep}, Some("end")) => Ok(polar(center, radius, start + sweep)),
            _ => Err(Error::Conflict("기준점이 현재 형상에 없습니다.").at_field("datum")),
        }
    }

    pub(super) fn field(mut self, field: &str) -> Result<f64>
    {
        self.field_mut(field).map(|value| *value)
    }

    fn field_mut(&mut self, field: &str) -> Result<&mut f64>
    {
        let value = match (self, field)
        {
            (Self::Line {start, ..}, "sx") => &mut start[0],
            (Self::Line {start, ..}, "sy") => &mut start[1],
            (Self::Line {end, ..}, "ex") => &mut end[0],
            (Self::Line {end, ..}, "ey") => &mut end[1],
            (Self::Arc {center, ..} | Self::Pad {center, ..}, "cx") => &mut center[0],
            (Self::Arc {center, ..} | Self::Pad {center, ..}, "cy") => &mut center[1],
            (Self::Arc {radius, ..}, "radius") => radius,
            (Self::Arc {start, ..}, "start") => start,
            (Self::Arc {sweep, ..}, "sweep") => sweep,
            (Self::Pad {rotation: Some(rotation), ..}, "rotation") => rotation,
            _ => return Err(Error::Conflict("스케치 치수가 가리키는 필드가 없습니다.").at_field("constraints")),
        };
        Ok(value)
    }

    pub(super) fn orientation(self, anchor: &Value) -> Result<f64>
    {
        match self
        {
            Self::Line {start, end} =>
            {
                let [x, y] = subtraction(end, start);
                Ok(y.atan2(x))
            }
            Self::Arc {start, sweep, ..} if anchor == "start" || anchor == "end" =>
            {
                let point = if anchor == "end" { start + sweep } else { start };
                Ok(point + FRAC_PI_2.copysign(sweep))
            }
            _ => Err(Error::Schema("접선에는 선 또는 원호의 끝점이 필요합니다.").at_field("constraints")),
        }
    }

    pub(super) fn line(self) -> Result<([f64; 2], [f64; 2])>
    {
        if let Self::Line {start, end} = self
        {
            return Ok((start, end));
        }
        Err(Error::Schema("선 길이와 축 관계에는 선을 선택하세요.").at_field("constraints"))
    }
}

fn selection() -> Error
{
    Error::Conflict("같은 기판 좌표계의 선·원호·패드를 선택하세요.").at_field("selection_ids")
}

pub(super) fn dot(a: [f64; 2], b: [f64; 2]) -> f64
{
    a[0] * b[0] + a[1] * b[1]
}

pub(super) fn distance(a: [f64; 2], b: [f64; 2]) -> f64
{
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn polar(center: [f64; 2], radius: f64, angle: f64) -> [f64; 2]
{
    let (sin, cos) = angle.sin_cos();
    [center[0] + radius * cos, center[1] + radius * sin]
}

fn close(a: f64, b: f64) -> bool
{
    (a - b).abs() <= (a.abs().max(b.abs()) * 1e-9).max(1e-8)
}
