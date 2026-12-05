//! @brief 제조 교환 원문에서 명시 동박 중심선과 실제 원호를 구성한다.

use serde_json::{Value, json};

type Point = [f64;2];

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

fn distance(a: Point, b: Point) -> f64
{
    (a[0]-b[0]).hypot(a[1]-b[1])
}
