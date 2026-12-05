//! @brief 종이 위 치수선·화살표·글자 영역의 실제 교차를 계산한다.

use super::{Group, Kind};
use crate::project::drawing::Point;

pub(super) const CLEARANCE: f64 = 0.45;
pub(super) const TOLERANCE: f64 = 1e-7;
pub(in crate::project::drawing::annotations) const TEXT_HEIGHT: f64 = 2.5;

pub(in crate::project::drawing::annotations) type Area = [f64;4];

#[derive(Clone, Copy, Eq, PartialEq)]
pub(in crate::project::drawing::annotations) enum Part
{
    Extension,
    Line,
    Arrow,
}

impl Part
{
    pub(in crate::project::drawing::annotations) fn name(self) -> &'static str
    {
        match self
        {
            Self::Extension => "extension",
            Self::Line => "line",
            Self::Arrow => "arrow",
        }
    }
}

#[derive(Clone, Copy)]
pub(in crate::project::drawing::annotations) struct Segment
{
    pub part: Part,
    pub a: Point,
    pub b: Point,
    bounds: Area,
}

impl Segment
{
    fn new(part: Part, a: Point, b: Point) -> Self
    {
        Self {part,a,b,bounds:[a[0].min(b[0]),a[1].min(b[1]),a[0].max(b[0]),a[1].max(b[1])]}
    }
}

pub(in crate::project::drawing::annotations) struct Candidate
{
    pub point: Point,
    pub label: Area,
    pub extent: Area,
    pub segments: Vec<Segment>,
    pub self_overlap: bool,
    pub pinned: bool,
}

/// @brief 소수 여섯 자리의 종이 좌표를 일관되게 기록한다.
pub(super) fn rounded(point: Point) -> Point
{
    point.map(|value| format!("{value:.6}").parse().expect("유한 종이 좌표"))
}

pub(super) fn distance(a: Point, b: Point) -> f64
{
    (b[0]-a[0]).hypot(b[1]-a[1])
}

fn shift(point: Point, direction: Point, amount: f64) -> Point
{
    [point[0]+direction[0]*amount,point[1]+direction[1]*amount]
}

fn direction(a: Point, b: Point) -> Point
{
    let length = distance(a,b);
    if length > TOLERANCE
    {
        [(b[0]-a[0])/length,(b[1]-a[1])/length]
    }
    else
    {
        [1.0,0.0]
    }
}

fn dot_from(point: Point, origin: Point, direction: Point) -> f64
{
    let [first,second] = [0,1].map(|axis| (point[axis]-origin[axis])*direction[axis]);
    // 투영이 정확히 0이면 치수선의 기본 방향을 양의 0에서 정한다.
    0.0+first+second
}

pub(super) fn label_box([x,y]: Point, label: &str) -> Area
{
    let half = TEXT_HEIGHT*label.chars().map(|ch| if ch.is_ascii() {0.65} else {1.05}).sum::<f64>()/2.0;
    [x-half,y-TEXT_HEIGHT*0.27,x+half,y+TEXT_HEIGHT]
}

pub(super) fn inside([x0,y0,x1,y1]: Area, [left,bottom,right,top]: Area) -> bool
{
    left <= x0 && bottom <= y0 && x1 <= right && y1 <= top
}

fn overlapping(a: Area, b: Area) -> bool
{
    a[0] <= b[2]+CLEARANCE && b[0] <= a[2]+CLEARANCE && a[1] <= b[3]+CLEARANCE && b[1] <= a[3]+CLEARANCE
}

fn distance_to_segment(point: Point, a: Point, b: Point) -> f64
{
    let delta = [b[0]-a[0],b[1]-a[1]];
    let squared = delta[0]*delta[0]+delta[1]*delta[1];
    if squared <= TOLERANCE*TOLERANCE
    {
        return distance(point,a);
    }
    let t = (dot_from(point,a,delta)/squared).clamp(0.0,1.0);
    (point[0]-a[0]-t*delta[0]).hypot(point[1]-a[1]-t*delta[1])
}

fn segments_close(a: Point, b: Point, c: Point, d: Point) -> bool
{
    let cross = |p: Point,q: Point,r: Point| (q[0]-p[0])*(r[1]-p[1])-(q[1]-p[1])*(r[0]-p[0]);
    cross(a,b,c)*cross(a,b,d) < 0.0 && cross(c,d,a)*cross(c,d,b) < 0.0
        || [distance_to_segment(a,c,d),distance_to_segment(b,c,d),distance_to_segment(c,a,b),
            distance_to_segment(d,a,b)].into_iter().any(|distance| distance <= CLEARANCE)
}

fn hits_label(label: Area, segment: Segment) -> bool
{
    if !overlapping(label,segment.bounds)
    {
        return false;
    }
    let [x,y,w,v] = label;
    if [segment.a,segment.b].into_iter().any(|[u,t]| (x..=w).contains(&u) && (y..=v).contains(&t))
    {
        return true;
    }
    let corners = [[x,y],[w,y],[w,v],[x,v]];
    corners.iter().zip(corners.iter().cycle().skip(1)).any(|(&a,&b)| segments_close(segment.a,segment.b,a,b))
}

/// @brief 치수 본체, 열린 화살표 및 문자의 실제 간격을 종이 밀리미터로 대조한다.
pub(super) fn collision(a: &Candidate, b: &Candidate) -> bool
{
    if !overlapping(a.extent,b.extent)
    {
        return false;
    }
    let first = a.segments.iter().copied().filter(|segment| segment.part != Part::Extension);
    let second = b.segments.iter().copied().filter(|segment| segment.part != Part::Extension);
    overlapping(a.label,b.label) || first.clone().any(|segment| hits_label(b.label,segment))
        || second.clone().any(|segment| hits_label(a.label,segment))
        || first.into_iter().any(|one| second.clone().any(|two| overlapping(one.bounds,two.bounds) && segments_close(one.a,one.b,two.a,two.b)))
}

fn arrow(segments: &mut Vec<Segment>, tip: Point, back: Point, size: f64)
{
    let normal = [-back[1],back[0]];
    let end = shift(tip,back,size);
    for sign in [-1.0,1.0]
    {
        segments.push(Segment::new(Part::Arrow,tip,shift(end,normal,sign*size*0.37)));
    }
}

/// @brief 원래 두 점에서 연장한 치수선을 글자와 평행하게 놓는다.
fn size_line(segments: &mut Vec<Segment>, a: Point, b: Point, point: Point, label: Area)
{
    let span = distance(a,b);
    if span <= TOLERANCE
    {
        return;
    }
    let unit = direction(a,b);
    let normal = [-unit[1],unit[0]];
    let distance_from = dot_from(point,a,normal);
    let half = (label[2]-label[0])/2.0;
    let height = if normal[1]*distance_from < 0.0 {TEXT_HEIGHT} else {TEXT_HEIGHT*0.27};
    let margin = normal[0].abs()*half+normal[1].abs()*height+1.55;
    let offset = distance_from-margin.copysign(distance_from);
    let [p,q] = [shift(a,normal,offset),shift(b,normal,offset)];
    if offset.abs() > TOLERANCE
    {
        segments.extend([Segment::new(Part::Extension,a,p),Segment::new(Part::Extension,b,q)]);
    }
    let size = 1.55;
    let outside = span < 2.0*size+1.25;
    let sign = if outside {-1.0} else {1.0};
    arrow(segments,p,unit,sign*size);
    arrow(segments,q,unit,-sign*size);
    let [mut start,mut end] = if outside {[shift(p,unit,-size-0.45),shift(q,unit,size+0.45)]} else {[p,q]};
    let lead = dot_from(point,start,unit);
    if lead < 0.0
    {
        start = shift(start,unit,lead);
    }
    else if lead > distance(start,end)
    {
        end = shift(start,unit,lead);
    }
    segments.push(Segment::new(Part::Line,start,end));
}

fn leader(segments: &mut Vec<Segment>, tip: Point, point: Point, label: Area)
{
    let unit = direction(tip,point);
    let normal = [-unit[0],-unit[1]];
    let distance_from = normal.into_iter().enumerate().filter(|(_,component)| component.abs() > TOLERANCE)
        .map(|(axis,component)| (label[if component > 0.0 {axis+2} else {axis}]-point[axis])/component)
        .reduce(f64::min).expect("리더의 유한한 방향");
    if distance(tip,point) <= distance_from+0.9
    {
        return;
    }
    let end = shift(point,normal,distance_from+0.8);
    let length = distance(tip,end);
    if length > 0.3
    {
        segments.push(Segment::new(Part::Line,tip,end));
        arrow(segments,tip,unit,1.45_f64.min(length));
    }
}

/// @brief 후보의 선·화살표·글자 상자와 자기 충돌을 계산한다.
pub(super) fn candidate(group: &Group<'_>, point: Point) -> Candidate
{
    let point = rounded(point);
    let label = label_box(point,&group.label);
    let [a,b] = group.anchors;
    let mut segments = Vec::new();
    if matches!(group.kind,Kind::Linear | Kind::BoardX | Kind::BoardY)
    {
        size_line(&mut segments,a,b,point,label);
    }
    else if group.kind == Kind::Hole && group.projected
    {
        let elbow = [b[0],a[1]];
        size_line(&mut segments,a,elbow,[point[0],point[1]-0.6],label);
        size_line(&mut segments,elbow,b,[point[0]-0.6,point[1]],label);
        if segments.is_empty()
        {
            leader(&mut segments,b,point,label);
        }
    }
    else
    {
        leader(&mut segments,b,point,label);
    }
    let extent = segments.iter().fold(label,|[x,y,w,v],segment| {
        let [a,b,c,d] = segment.bounds;
        [x.min(a),y.min(b),w.max(c),v.max(d)]
    });
    let self_overlap = segments.is_empty() || segments.iter().any(|&segment| segment.part != Part::Extension && hits_label(label,segment));
    Candidate {point,label,extent,segments,self_overlap,pinned:false}
}

pub(in crate::project::drawing::annotations) fn fixed_label(point: Point, label: &str) -> Candidate
{
    let label = label_box(point,label);
    Candidate {point,label,extent:label,segments:Vec::new(),self_overlap:false,pinned:true}
}

/// @brief 글자 영역을 통과하는 보조선에서 실제로 보이는 부분을 반환한다.
pub(super) fn visible(segment: Segment, labels: &[Area]) -> Vec<Segment>
{
    if segment.part != Part::Extension
    {
        return vec![segment];
    }
    let [a,b] = [segment.a,segment.b];
    let delta = [b[0]-a[0],b[1]-a[1]];
    let mut gaps = Vec::<[f64;2]>::new();
    for &area in labels.iter().filter(|&&area| overlapping(segment.bounds,area))
    {
        let (mut low,mut high) = (0.0_f64,1.0_f64);
        for axis in 0..2
        {
            let [left,right] = [area[axis]-CLEARANCE,area[axis+2]+CLEARANCE];
            if delta[axis].abs() <= TOLERANCE
            {
                if !(left..=right).contains(&a[axis])
                {
                    (low,high) = (1.0,0.0);
                }
                continue;
            }
            let [start,end] = [(left-a[axis])/delta[axis],(right-a[axis])/delta[axis]];
            low = low.max(start.min(end));
            high = high.min(start.max(end));
        }
        if low < high
        {
            gaps.push([low,high]);
        }
    }
    gaps.sort_by(|a,b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let mut start = 0.0_f64;
    let mut output = Vec::new();
    for [low,high] in gaps.into_iter().chain([[1.0,1.0]])
    {
        if low-start > TOLERANCE
        {
            output.push(Segment::new(Part::Extension,shift(a,delta,start),shift(a,delta,low)));
        }
        start = start.max(high);
    }
    output
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn vertical_dimension_on_the_anchor_has_stable_offset()
    {
        let mut segments = Vec::new();
        let point = [93.75,145.0625];
        size_line(&mut segments,[93.75,145.375],[93.75,154.75],point,label_box(point,"D4 7.5 mm"));
        assert_eq!(segments[0].part.name(),"extension");
        assert!(segments[0].b[0] > point[0]);
    }
}
