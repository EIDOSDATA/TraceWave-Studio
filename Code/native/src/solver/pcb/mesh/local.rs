//! @brief 명시 간극과 급전에 적용할 축별 국부 격자 구간을 계산한다.

use super::{MIN_CELL_MM, coordinates, round_mm};
use crate::{Error,Result};
use serde::Deserialize;
use serde_json::{Value,json};
use std::collections::BTreeMap;
use uuid::Uuid;

const AXES: [char;3] = ['x','y','z'];
const MAX_RULES: usize = 16;

#[derive(Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(super) enum Rule
{
    Gap {name:String,bounds_mm:[[f64;2];3],priority:u8,max_cell_mm:BTreeMap<char,f64>},
    Port {object_id:Uuid,priority:u8,max_cell_mm:BTreeMap<char,f64>},
}

pub(super) struct Interval
{
    rule: usize,
    kind: &'static str,
    name: Value,
    bounds: [f64;2],
    requested: [[f64;2];3],
    priority: u8,
    width: f64,
}

/// @brief 모델 범위 안의 원래 기준선에 각 규칙을 연결한다.
pub(super) fn compile(document: &Value, rules: &[Rule], anchors: &mut [Vec<f64>;3], model: [[f64;2];3])
    -> Result<[Vec<Interval>;3]>
{
    if rules.len() > MAX_RULES
    {
        return Err(Error::Resource("국부 격자 조건은 최대 16개를 지원합니다."));
    }
    let mut compiled: [Vec<Interval>;3] = std::array::from_fn(|_| Vec::new());
    if rules.is_empty()
    {
        return Ok(compiled);
    }
    for axis in anchors.iter_mut()
    {
        axis.sort_unstable_by(f64::total_cmp);
    }
    for (index,rule) in rules.iter().enumerate()
    {
        let (kind, name, bounds, priority, widths) = match rule
        {
            Rule::Gap {name,bounds_mm,priority,max_cell_mm} =>
            {
                if name.trim() != name || name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control)
                    || bounds_mm.iter().zip(model).any(|([lo,hi],[min,max])| !(-1000.0..*hi).contains(lo)
                        || *hi > 1000.0 || *lo < min-1e-9 || *hi > max+1e-9)
                {
                    return Err(Error::Geometry("간극의 이름과 물리 범위는 현재 모델 내부의 유효한 값이어야 합니다."));
                }
                ("gap",json!(name),*bounds_mm,*priority,max_cell_mm)
            }
            Rule::Port {object_id,priority,max_cell_mm} =>
            {
                let port = document["ports"].as_array().into_iter().flatten().find(|row| row["id"] == json!(object_id))
                    .ok_or(Error::Geometry("국부 격자의 급전을 해석할 설계에서 찾을 수 없습니다."))?;
                let start: [f64;3] = coordinates(document,&port["excitation_box"]["start"])?;
                let stop: [f64;3] = coordinates(document,&port["excitation_box"]["stop"])?;
                let bounds = std::array::from_fn(|axis| [start[axis].min(stop[axis]),start[axis].max(stop[axis])]);
                ("port",json!(object_id),bounds,*priority,max_cell_mm)
            }
        };
        if priority > 100 || widths.is_empty() || widths.iter().any(|(axis,width)| {
            !AXES.contains(axis) || !(0.001..=5.0).contains(width)
        })
        {
            return Err(Error::Schema("국부 격자의 우선순위와 목표 폭이 지원 범위에 있어야 합니다."));
        }
        for (axis,coordinate) in AXES.into_iter().enumerate()
        {
            let Some(&width) = widths.get(&coordinate) else {continue;};
            let [mut start,mut stop] = bounds[axis];
            if start == stop
            {
                start -= width*0.5;
                stop += width*0.5;
            }
            let lower = insert_anchor(&mut anchors[axis],round_mm(start.max(model[axis][0])));
            let upper = insert_anchor(&mut anchors[axis],round_mm(stop.min(model[axis][1])));
            if upper-lower < MIN_CELL_MM-1e-12
            {
                return Err(Error::Geometry("국부 격자 범위가 실제 최소 격자 간격보다 작습니다."));
            }
            compiled[axis].push(Interval {rule:index,kind,name:name.clone(),bounds:[lower,upper],requested:bounds,priority,width});
        }
    }
    Ok(compiled)
}

fn insert_anchor(anchors: &mut Vec<f64>, value: f64) -> f64
{
    let position = anchors.partition_point(|line| *line < value);
    let candidates = &anchors[position.saturating_sub(1)..(position+1).min(anchors.len())];
    if let Some(&closest) = candidates.iter().min_by(|a,b| (*a-value).abs().total_cmp(&(*b-value).abs()))
        && (closest-value).abs() < MIN_CELL_MM
    {
        return closest;
    }
    anchors.insert(position,value);
    value
}

fn winner(rules: &[Interval], start: f64, stop: f64) -> Option<&Interval>
{
    rules.iter().filter(|rule| start >= rule.bounds[0]-1e-12 && stop <= rule.bounds[1]+1e-12)
        .max_by(|a,b| a.priority.cmp(&b.priority).then_with(|| b.width.total_cmp(&a.width)))
}

pub(super) fn width(rules: &[Interval], start: f64, stop: f64) -> Option<f64>
{
    winner(rules,start,stop).map(|rule| rule.width)
}

/// @brief 최종 격자에서 적용한 범위, 실제 폭과 우선순위로 제외된 구간을 기록한다.
pub(super) fn review(rules: &[Vec<Interval>;3],mesh: &[Vec<f64>;3]) -> Value
{
    let mut report = BTreeMap::new();
    for (axis,intervals) in rules.iter().enumerate()
    {
        for rule in intervals
        {
            let entry = report.entry(rule.rule).or_insert_with(|| {
                let mut row = json!({"kind":rule.kind,"priority":rule.priority,"bounds_mm":rule.requested,"axes":{}});
                row[if rule.kind == "gap" {"name"} else {"object_id"}] = rule.name.clone();
                row
            });
            let lines = &mesh[axis];
            let start = lines.partition_point(|line| *line < rule.bounds[0]-1e-12);
            let stop = lines.partition_point(|line| *line <= rule.bounds[1]+1e-12);
            let mut segments: Vec<(bool,usize,usize,f64)> = Vec::new();
            for first in start..stop.saturating_sub(1)
            {
                let applied = winner(intervals,lines[first],lines[first+1])
                    .is_some_and(|selected| rule.priority == selected.priority && rule.width == selected.width);
                let step = lines[first+1]-lines[first];
                if let Some(segment) = segments.last_mut().filter(|segment| segment.0 == applied)
                {
                    segment.2 += 1;
                    segment.3 = segment.3.max(step);
                }
                else
                {
                    segments.push((applied,first,1,step));
                }
            }
            let segments: Vec<_> = segments.into_iter().map(|(applied,first,cells,max)| {
                json!({"applied":applied,"bounds_mm":[lines[first],lines[first+cells]],"first_line":first,"cells":cells,"max_cell_mm":max})
            }).collect();
            entry["axes"][AXES[axis].to_string()] = json!({"target_cell_mm":rule.width,"effective_bounds_mm":rule.bounds,"segments":segments});
        }
    }
    json!({"schema":"rfad.pcb-local-mesh/0.1","rules":report.into_values().collect::<Vec<_>>()})
}
