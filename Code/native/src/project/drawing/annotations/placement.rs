//! @brief 사용자 고정 위치를 우선 배치하고 나머지 종이 치수를 자동 정렬한다.

mod geometry;
mod rim;
#[cfg(test)]
mod tests;

pub(super) use rim::Rim;

use super::Pin;
use crate::project::drawing::Point;
use geometry::{Candidate,candidate,collision,distance,inside,label_box,rounded,visible};
use serde_json::{Value,json};
use std::collections::{BTreeMap,BTreeSet};
use std::sync::OnceLock;

pub(super) use geometry::{Area, Part, TEXT_HEIGHT, fixed_label};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Kind
{
    BoardX,
    BoardY,
    Radial,
    Linear,
    Hole,
}

pub(super) struct Group<'a>
{
    pub source: &'a Value,
    pub key: &'a str,
    pub title: String,
    pub label: String,
    pub kind: Kind,
    pub anchors: [Point;2],
    pub projected: bool,
    pub preferred: Point,
}

fn candidates(group: &Group<'_>, bounds: Area) -> impl Iterator<Item=Point>
{
    static OFFSETS: OnceLock<Vec<[i32;2]>> = OnceLock::new();
    let offsets = OFFSETS.get_or_init(|| {
        let mut rows = (-8_i32..=8).flat_map(|x| (-8..=8).map(move |y| [x,y])).collect::<Vec<_>>();
        rows.sort_by_key(|&[x,y]| (x*x+y*y,x.abs(),y < 0,x < 0));
        rows
    });
    let [x,y] = group.preferred;
    let [left,bottom,right,top] = bounds;
    let [a,b,c,d] = label_box([0.0,0.0],&group.label);
    let mut seen = BTreeSet::new();
    offsets.iter().filter_map(move |&[dx,dy]| {
        let point = rounded([(x+f64::from(dx)*6.0).max(left-a+0.1).min(right-c-0.1),
            (y+f64::from(dy)*6.0).max(bottom-b+0.1).min(top-d-0.1)]);
        seen.insert(point.map(f64::to_bits)).then_some(point)
    })
}

/// @brief 인접 치수와의 충돌 수보다 도면 영역 이탈이나 외곽선의 글자 침범에 큰 비용을 준다.
fn cost(choice: &Candidate, peers: &[&Candidate], bounds: Area, cutoff: usize, rim: Option<Rim>) -> usize
{
    let mut count = 0;
    if !inside(choice.extent, bounds) || choice.self_overlap
    {
        count += 2 * (peers.len() + 1);
    }
    if rim.is_some_and(|circle| circle.crosses(choice.label))
    {
        count += peers.len() + 1;
    }
    for peer in peers
    {
        if count >= cutoff
        {
            break;
        }
        count += usize::from(collision(choice,peer));
    }
    count
}

fn best(group: &Group<'_>, peers: &[&Candidate], bounds: Area, mut choice: Candidate, rim: Option<Rim>) -> Candidate
{
    let mut score = cost(&choice,peers,bounds,usize::MAX,rim);
    for point in candidates(group,bounds)
    {
        if score == 0
        {
            break;
        }
        let trial = candidate(group,point);
        let next = cost(&trial,peers,bounds,score,rim);
        if next < score
        {
            choice = trial;
            score = next;
        }
    }
    choice
}

/// @brief 유효한 고정 위치를 먼저 확보하고 충돌과 배치 불가 사유를 함께 반환한다.
pub(super) fn arrange<'a>(groups: &[Group<'_>], bounds: Area, pins: impl Iterator<Item=&'a Pin>, fixed: &[Candidate],
    rim: Option<Rim>)
    -> (Vec<Candidate>,Value)
{
    let indexed = groups.iter().enumerate().map(|(i,group)| ((group.source.as_str().unwrap_or_default(),group.key),i))
        .collect::<BTreeMap<_,_>>();
    let mut allocated = std::iter::repeat_with(|| None).take(groups.len()).collect::<Vec<Option<Candidate>>>();
    let mut unavailable = Vec::new();
    for pin in pins
    {
        let id = pin.source_id.to_string();
        let Some(&index) = indexed.get(&(id.as_str(),pin.key.as_str())) else
        {
            unavailable.push(json!({"source_id":pin.source_id,"key":pin.key,"reason":"현재 뷰에 기입할 치수가 없습니다."}));
            continue;
        };
        let mut choice = candidate(&groups[index],pin.point_mm);
        if !inside(choice.label,bounds)
        {
            unavailable.push(json!({"source_id":pin.source_id,"key":pin.key,"reason":"수동 위치가 현재 도면 영역을 벗어납니다."}));
            continue;
        }
        choice.pinned = true;
        allocated[index] = Some(choice);
    }
    for (index,group) in groups.iter().enumerate()
    {
        if allocated[index].is_none()
        {
            let first = candidate(group,candidates(group,bounds).next().expect("유한 종이 후보"));
            let peers = allocated.iter().flatten().chain(fixed).collect::<Vec<_>>();
            allocated[index] = Some(best(group,&peers,bounds,first,rim));
        }
    }
    for (index,group) in groups.iter().enumerate().rev()
    {
        if allocated[index].as_ref().is_some_and(|item| item.pinned)
        {
            continue;
        }
        let current = allocated[index].take().expect("앞서 자동 선택한 치수");
        let peers = allocated.iter().flatten().chain(fixed).collect::<Vec<_>>();
        allocated[index] = Some(best(group,&peers,bounds,current,rim));
    }
    let mut allocated = allocated.into_iter().flatten().collect::<Vec<_>>();
    let mut collisions = Vec::new();
    let mut moved = 0;
    let mut pinned = 0;
    for (index,(item,group)) in allocated.iter().zip(groups).enumerate()
    {
        if item.self_overlap || !inside(item.extent,bounds)
            || rim.is_some_and(|circle| circle.crosses(item.label))
            || allocated.iter().enumerate().any(|(other,peer)| index != other && collision(item,peer))
            || fixed.iter().any(|peer| collision(item,peer))
        {
            collisions.push(json!({"source_id":group.source,"key":group.key,"title":group.title}));
        }
        pinned += usize::from(item.pinned);
        moved += usize::from(!item.pinned && distance(item.point,group.preferred) > 1e-5);
    }
    let labels = allocated.iter().chain(fixed).map(|item| item.label).collect::<Vec<_>>();
    for item in &mut allocated
    {
        item.segments = item.segments.iter().flat_map(|&segment| visible(segment,&labels)).collect();
    }
    (allocated,json!({"moved":moved,"pinned":pinned,"collisions":collisions,"unavailable":unavailable}))
}
