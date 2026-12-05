//! @brief 제조 교환 원문에서 명시 동박 중심선과 실제 원호를 구성한다.

use serde_json::{Value, json};

pub(super) mod regions;

pub(super) type Point = [f64;2];

pub(super) struct Trace<'a>
{
    pub layer: &'a str,
    pub net: &'a str,
    pub source: String,
    pub width: f64,
    pub start: Point,
    pub end: Point,
    pub arc: Option<(Point,bool)>,
}

/// @brief 실제로 닫힌 수치 범위와 진행 방향을 갖는 중심선만 편집 후보로 제공한다.
pub(super) fn trace(input: Trace<'_>) -> Option<Value>
{
    if input.layer.is_empty() || !input.width.is_finite() || input.width <= 0.0 || input.start == input.end
        || [input.start,input.end].into_iter().chain(input.arc.map(|(center,_)| center))
            .flatten().any(|value| !value.is_finite() || value.abs() > 1e6)
    {
        return None;
    }
    let mut entry = json!({"layer":input.layer,"net":input.net,"source_id":input.source,"width_mm":input.width,
        "start_mm":input.start,"end_mm":input.end,"kind":"line_path"});
    if let Some((center,clockwise)) = input.arc
    {
        let radius = distance(input.start,center);
        if radius < 1e-6 || (radius-distance(input.end,center)).abs() > 2e-6
        {
            return None;
        }
        let angle = |p: Point| (p[1]-center[1]).atan2(p[0]-center[0]).to_degrees();
        let (first,last) = (angle(input.start),angle(input.end));
        let sweep = if clockwise {-((first-last).rem_euclid(360.0))} else {(last-first).rem_euclid(360.0)};
        if sweep.abs() < 1e-8
        {
            return None;
        }
        entry["kind"] = json!("arc_path");
        entry["center_mm"] = json!(center);
        entry["radius_mm"] = json!(radius);
        entry["start_angle_deg"] = json!(first);
        entry["sweep_angle_deg"] = json!(sweep);
    }
    Some(entry)
}

pub(super) fn distance(a: Point, b: Point) -> f64
{
    (a[0]-b[0]).hypot(a[1]-b[1])
}

/// @brief 좌표와 치수는 원문에 명시한 유한한 값이 있는 경우에만 옮긴다.
pub(super) fn number(raw: Option<&str>, scale: f64) -> Option<f64>
{
    let value = raw?.trim().parse::<f64>().ok()?*scale;
    (value.is_finite() && value.abs() <= 1e6).then_some(value)
}

pub(super) fn point(x: Option<&str>, y: Option<&str>, scale: f64) -> Option<Point>
{
    Some([number(x,scale)?,number(y,scale)?])
}

/// @brief 배치각은 반 회전에서 원문의 최근접 짝수 회전 기준을 유지한다.
pub(super) fn angle_remainder(angle: f64) -> f64
{
    angle-(angle/360.0).round_ties_even()*360.0
}
