//! @brief CAM 기판 외곽에서 유한한 직선과 정확히 한 바퀴인 원을 확인한다.

use super::*;

const COORD_TOLERANCE_MM: f64 = 1e-6;
const TURN_TOLERANCE_DEG: f64 = 1e-8;
const OPEN_ARC: Error = Error::Unsupported("열린 원호나 복합 CAM 경계를 원형 절삭으로 추정할 수 없습니다.");

pub(super) struct Arc
{
    pub center: Point,
    pub radius: f64,
    pub sweep: f64,
    start: Point,
    end: Point,
}

struct Circle
{
    first: Arc,
    last: Point,
    total: f64,
}

impl Arc
{
    pub(super) fn read(edge: &Value) -> Result<Self>
    {
        if edge["kind"] != "arc"
        {
            return Err(OPEN_ARC);
        }
        let sweep = model::number(&edge["sweep_deg"])?;
        if sweep == 0.0 || sweep.abs() > 360.0+TURN_TOLERANCE_DEG
        {
            return Err(OPEN_ARC);
        }
        Ok(Self {center:model::read_point(&edge["center"])?,radius:positive(&edge["radius"])?,
            sweep,start:model::read_point(&edge["start"])?,end:model::read_point(&edge["end"])?})
    }
}

impl Circle
{
    fn new(first: Arc) -> Self
    {
        Self {last:first.end,total:first.sweep,first}
    }

    fn add(&mut self, arc: Arc) -> Result<()>
    {
        if distance(arc.center,self.first.center) > COORD_TOLERANCE_MM
            || (arc.radius-self.first.radius).abs() > COORD_TOLERANCE_MM
            || distance(arc.start,self.last) > COORD_TOLERANCE_MM
            || arc.sweep*self.first.sweep <= 0.0
        {
            return Err(OPEN_ARC);
        }
        self.total += arc.sweep;
        self.last = arc.end;
        if self.total.abs() > 360.0+TURN_TOLERANCE_DEG
        {
            return Err(OPEN_ARC);
        }
        Ok(())
    }

    fn closed(&self) -> bool
    {
        (self.total.abs()-360.0).abs() <= TURN_TOLERANCE_DEG
            && distance(self.last,self.first.start) <= COORD_TOLERANCE_MM
    }
}

/// @brief 기판 외곽의 밝은 stroke만 기존 보드와 대조할 원·선 경계로 만든다.
pub(super) fn edges(objects: &[Value]) -> Result<Vec<Value>>
{
    if objects.len() > 1088
    {
        return Err(Error::Resource("CAM 기판 경계의 유한 읽기 상한을 초과했습니다."));
    }
    let mut result = Vec::new();
    let mut current: Option<Circle> = None;
    for object in objects
    {
        if object["kind"] != "stroke" || object["polarity"] != "dark"
        {
            return Err(Error::Unsupported("기판 Profile은 닫힌 밝은 원·직선 경계만 대조합니다."));
        }
        let edge = &object["edge"];
        if edge["kind"] == "line"
        {
            if current.is_some()
            {
                return Err(OPEN_ARC);
            }
            result.push(json!({"kind":"line","start_mm":edge["start"],"end_mm":edge["end"]}));
        }
        else
        {
            let arc = Arc::read(edge)?;
            if let Some(circle) = current.as_mut()
            {
                circle.add(arc)?;
            }
            else
            {
                current = Some(Circle::new(arc));
            }
            if current.as_ref().is_some_and(Circle::closed)
            {
                let circle = current.take().expect("검증된 원 경계");
                result.push(json!({"kind":"circle","center_mm":circle.first.center,"radius_mm":circle.first.radius}));
            }
        }
    }
    if current.is_some()
    {
        return Err(OPEN_ARC);
    }
    Ok(result)
}

/// @brief 제조 이미지의 단일 곡선 경계가 정확한 완전 원인지 확인한다.
pub(super) fn closed_circle(edges: &[Value]) -> Result<(Point,f64)>
{
    let (first,remaining) = edges.split_first().ok_or(OPEN_ARC)?;
    let mut circle = Circle::new(Arc::read(first)?);
    for edge in remaining
    {
        circle.add(Arc::read(edge)?)?;
    }
    if !circle.closed()
    {
        return Err(OPEN_ARC);
    }
    Ok((circle.first.center,circle.first.radius))
}
