//! @brief 제조 원문의 같은 층·넷 동박을 법적 경계, 절연 구멍과 원본 조각에 결합한다.

use super::Point;
use geo::algorithm::orient::{Direction,Orient};
use geo::{Area,BoundingRect,InteriorPoint,Intersects,LineString,Polygon,Validation};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::overlay::{FloatOverlay,OverlayOptions};
use serde_json::{Value, json};
use std::cmp::Ordering;
use std::collections::{BTreeMap,BTreeSet};

const MAX_PIECES: usize = 512;
const MAX_INPUT_POINTS: usize = 8192;
const MAX_OUTPUT_POINTS: usize = 64;
const MAX_OUTPUT_HOLES: usize = 8;
const MAX_EXAMPLES: usize = 128;
const MERGE_ERROR: &str = "같은 넷의 양극성 동박 합집합을 계산할 수 없습니다.";

struct Piece
{
    source: String,
    loops: Vec<Vec<Point>>,
}

struct Group<'a>
{
    layer: &'a str,
    net: &'a str,
    pieces: Vec<Piece>,
}

#[derive(Default)]
pub(in crate::project::pcb_import) struct RegionInput<'a>
{
    keys: BTreeMap<(&'a str,&'a str),usize>,
    groups: Vec<Group<'a>>,
    output: Regions,
}

#[derive(Default)]
pub(in crate::project::pcb_import) struct Regions
{
    pub areas: Vec<Value>,
    pub exclusions: Vec<Value>,
    pub exclusion_count: usize,
    pub reasons: BTreeSet<&'static str>,
}

impl<'a> RegionInput<'a>
{
    /// @brief 원문에 처음 등장한 층·넷과 그 조각 순서를 유지한다.
    pub(in crate::project::pcb_import) fn add(&mut self, layer: &'a str, net: &'a str, source: String, loops: Vec<Vec<Point>>)
    {
        let index = *self.keys.entry((layer,net)).or_insert_with(|| {
            let index = self.groups.len();
            self.groups.push(Group {layer,net,pieces:Vec::new()});
            index
        });
        self.groups[index].pieces.push(Piece {source,loops});
    }

    pub(in crate::project::pcb_import) fn omit(&mut self, layer: Option<&str>, source: &str, reason: &'static str)
    {
        self.output.omit(layer,source,reason);
    }

    /// @brief 유한한 입력을 같은 층과 넷에 한해 병합하고 낱개 오류는 고정 보고서에 남긴다.
    pub(in crate::project::pcb_import) fn finish(mut self) -> Regions
    {
        for group in self.groups
        {
            self.output.merge(group);
        }
        self.output
    }
}

impl Regions
{
    fn omit(&mut self, layer: Option<&str>, source: &str, reason: &'static str)
    {
        self.exclusion_count += 1;
        self.reasons.insert(reason);
        if self.exclusions.len() < MAX_EXAMPLES
        {
            self.exclusions.push(json!({"layer":layer,"source_id":source,"reason":reason}));
        }
    }

    fn merge(&mut self, group: Group<'_>)
    {
        let Group {layer,net,pieces} = group;
        if pieces.len() > MAX_PIECES || pieces.iter().flat_map(|piece| &piece.loops).map(Vec::len).sum::<usize>() > MAX_INPUT_POINTS
        {
            self.omit(Some(layer),net,"동일 넷의 동박 조각/꼭짓점 한도를 넘습니다.");
            return;
        }
        let mut valid = Vec::new();
        for piece in pieces
        {
            let polygon = polygon(piece.loops);
            if let Some(witness) = polygon.as_ref().filter(|polygon| polygon.is_valid() && polygon.unsigned_area() > 0.0)
                .and_then(InteriorPoint::interior_point)
            {
                valid.push((piece.source,polygon.expect("검증한 원문 동박에 외곽이 필요합니다."),witness));
            }
            else
            {
                self.omit(Some(layer),&piece.source,"자가 교차, 겹친 구멍 또는 0 면적 경계입니다.");
            }
        }
        if valid.is_empty()
        {
            return;
        }
        let mut contours = Vec::new();
        for (_,polygon,_) in &valid
        {
            let oriented = polygon.orient(Direction::Default);
            contours.push(ring(oriented.exterior()));
            contours.extend(oriented.interiors().iter().map(ring));
        }
        let mut overlay = FloatOverlay::<Point,i64>::from_subj_custom(&contours,OverlayOptions::ogc(),Default::default());
        let mut islands: Vec<_> = overlay.overlay(OverlayRule::Subject,FillRule::Positive).into_iter().filter_map(polygon).collect();
        if islands.is_empty()
        {
            self.omit(Some(layer),net,MERGE_ERROR);
            return;
        }
        islands.sort_by(|a,b| order(&bounds(a),&bounds(b)));
        for (index,island) in islands.into_iter().enumerate()
        {
            if !island.is_valid() || island.interiors().len() > MAX_OUTPUT_HOLES
            {
                self.omit(Some(layer),net,"연결 동박의 외곽 또는 절연 구멍 수가 프로젝트 한도를 넘습니다.");
                continue;
            }
            let total = std::iter::once(island.exterior()).chain(island.interiors())
                .map(|line| line.0.len().saturating_sub(1)).sum::<usize>();
            if total > MAX_OUTPUT_POINTS
            {
                self.omit(Some(layer),net,"동박 외곽과 구멍을 합한 꼭짓점 수가 프로젝트 한도를 넘습니다.");
                continue;
            }
            let origins: Vec<_> = valid.iter().filter(|(_,_,witness)| island.intersects(witness))
                .map(|(source,_,_)| source.as_str()).collect();
            let Some(first) = origins.first() else
            {
                self.omit(Some(layer),net,MERGE_ERROR);
                continue;
            };
            let outer = ring(island.exterior());
            let mut holes: Vec<_> = island.interiors().iter().map(ring).collect();
            holes.sort_by(|a,b| order(&a[0],&b[0]));
            self.areas.push(json!({"layer":layer,"net":net,"source_id":format!("{first}:island:{index}"),"source_features":origins,
                "outer_mm":outer,"holes_mm":holes,"area_mm2":island.unsigned_area()}));
        }
    }
}

/// @brief 유효한 링의 동일한 점으로 Geo의 닫힌 내부 검증 표현을 구성한다.
pub(in crate::project::pcb_import) fn polygon(loops: Vec<Vec<Point>>) -> Option<Polygon<f64>>
{
    let mut lines = loops.into_iter().map(|ring| LineString::from(ring.into_iter().map(|[x,y]| (x,y)).collect::<Vec<_>>()));
    let outer = lines.next()?;
    Some(Polygon::new(outer,lines.collect()))
}

/// @brief 보고서의 각 링은 방향을 유지하며 좌표 사전순의 시작점을 고정한다.
pub(in crate::project::pcb_import) fn ring(line: &LineString<f64>) -> Vec<Point>
{
    let mut points: Vec<_> = line.0[..line.0.len().saturating_sub(1)].iter()
        .map(|point| [point.x,point.y].map(|value| if value == 0.0 {0.0} else {value})).collect();
    if let Some((start,_)) = points.iter().enumerate().min_by(|(_,first),(_,second)| order(*first,*second))
    {
        points.rotate_left(start);
    }
    points
}

pub(in crate::project::pcb_import) fn bounds(polygon: &Polygon<f64>) -> [f64;4]
{
    polygon.bounding_rect().map_or([0.0;4], |rectangle| {
        [rectangle.min().x,rectangle.min().y,rectangle.max().x,rectangle.max().y]
    })
}

fn order(a: &[f64], b: &[f64]) -> Ordering
{
    a.iter().zip(b).map(|(a,b)| a.total_cmp(b)).find(|order| *order != Ordering::Equal).unwrap_or(Ordering::Equal)
}
