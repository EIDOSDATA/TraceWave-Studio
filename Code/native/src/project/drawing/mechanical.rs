//! @brief 봉인 기판의 내부 절삭과 기본 적층 관통 가공을 도면 경계에 적용한다.

use super::{curve_boolean, dimensions, edges::{self, Edge}};
use crate::{Error, Result};
use serde_json::Value;

const CUTOUTS: &str = "board.cutouts";
const HOLES: &str = "pcb.holes";

struct Opening<'a>
{
    source: &'a Value,
    name: &'a str,
    projected: Value,
    boundary: Vec<Edge>,
    bore: Option<Vec<Edge>>,
}

pub(in crate::project) struct Mechanical<'a>
{
    cutouts: Vec<Opening<'a>>,
    holes: Vec<Opening<'a>>,
}

pub(super) struct PlatedHole<'a>
{
    pub id: &'a Value,
    pub name: &'a str,
    pub net: &'a Value,
    pub loops: [&'a [Edge];2],
}

impl<'a> Mechanical<'a>
{
    /// @brief CAD와 같은 원본 좌표 및 완성 치수로 실제 절삭 경계를 만든다.
    pub(in crate::project) fn read(document: &'a Value) -> Result<Self>
    {
        let frame = &document["frames"]["board"];
        let cutouts = crate::cadrun::project_openings(document,document["board"].get("cutouts"),frame,false)?;
        let hole_records = &document["pcb"]["holes"];
        let holes = if hole_records.as_array().is_some_and(|rows| !rows.is_empty())
        {
            crate::cadrun::project_pcb_holes(document,frame)?
        }
        else
        {
            Vec::new()
        };
        Ok(Self {cutouts:openings(&document["board"]["cutouts"],cutouts)?,holes:openings(hole_records,holes)?})
    }

    /// @brief 도금 홀의 외벽과 완성 구멍을 같은 원본으로 연결한다.
    pub(super) fn plated(&self) -> impl Iterator<Item=PlatedHole<'_>>
    {
        self.holes.iter().filter_map(|opening| Some(PlatedHole {
            id:&opening.source["id"],name:opening.name,net:&opening.projected["net_id"],
            loops:[opening.boundary.as_slice(),opening.bore.as_deref()?],
        }))
    }

    /// @brief 기준 홀 표에서 원래 수량을 확인할 수 있도록 완성 가공 정보를 제공한다.
    pub(super) fn hole_sources(&self) -> impl Iterator<Item=(&Value,&Value)>
    {
        self.holes.iter().map(|opening| (opening.source,&opening.projected))
    }

    /// @brief 외곽선은 내부 절삭을, 채워진 재료는 기본 적층의 실제 가공 외벽까지 반영한다.
    pub(super) fn apply(&self, subject: Vec<Vec<Edge>>, outline_only: bool) -> Result<Vec<Vec<Edge>>>
    {
        let holes = if outline_only {&[][..]} else {self.holes.as_slice()};
        remove(subject,self.cutouts.iter().chain(holes).map(|opening| opening.boundary.as_slice()))
    }

    /// @brief 명시한 피복층만 완성 구멍 치수로 가공한다.
    pub(super) fn apply_surface(&self, subject: Vec<Vec<Edge>>, surface: &Value) -> Result<Vec<Vec<Edge>>>
    {
        let cutters = self.cutouts.iter().chain(&self.holes)
            .filter(|opening| opening.projected["surface_cut_ids"].as_array().is_some_and(|ids| ids.contains(surface)))
            .map(|opening| opening.bore.as_deref().unwrap_or(&opening.boundary));
        remove(subject,cutters)
    }

    /// @brief 저장한 제조 가공의 재료 제거 경계를 원본 순서로 제공한다.
    pub(in crate::project) fn cutters(&self) -> impl Iterator<Item = &[Edge]>
    {
        self.cutouts.iter().chain(&self.holes).map(|opening| opening.boundary.as_slice())
    }

    /// @brief 도면 뷰에 포함된 제조 원본의 치수와 미정 상태를 추가한다.
    pub(super) fn dimensions(&self, document: &Value, outline_only: bool) -> Result<Vec<Value>>
    {
        let holes = if outline_only {&[][..]} else {self.holes.as_slice()};
        let mut output = Vec::new();
        for (prefix,openings) in [(CUTOUTS,self.cutouts.as_slice()),(HOLES,holes)]
        {
            for opening in openings
            {
                output.extend(dimensions::mechanical(document,prefix,opening.source,&opening.projected)?);
            }
        }
        Ok(output)
    }
}

fn remove<'a>(mut subject: Vec<Vec<Edge>>, cutters: impl Iterator<Item=&'a [Edge]>) -> Result<Vec<Vec<Edge>>>
{
    for cutter in cutters
    {
        subject = curve_boolean::difference(&subject,cutter)?;
        if subject.is_empty()
        {
            return Err(Error::Geometry("기계 절삭으로 도면의 원본 재료 전체가 제거됩니다."));
        }
    }
    Ok(subject)
}

/// @brief 개정의 원래 순서대로 절삭부와 제조 홀의 이름과 치수 출처를 찾는다.
pub(super) fn sources(document: &Value) -> impl Iterator<Item=&Value>
{
    [&document["board"]["cutouts"],&document["pcb"]["holes"]].into_iter().filter_map(Value::as_array).flatten()
}

fn openings(source: &Value, projected: Vec<Value>) -> Result<Vec<Opening<'_>>>
{
    let records = source.as_array().map_or(&[][..],Vec::as_slice);
    records.iter().zip(projected).map(|(source,projected)| {
        let shape = &projected["shape"];
        let name = source["name"].as_str().ok_or(Error::Integrity("도면의 가공 원본 이름이 없습니다."))?;
        let offset = projected["plating_thickness_mm"].as_f64();
        let bore = offset.map(|_| boundary(shape,0.0)).transpose()?;
        let boundary = boundary(shape,offset.unwrap_or(0.0))?;
        Ok(Opening {source,name,projected,boundary,bore})
    }).collect()
}

/// @brief 슬롯 중심선은 유지하고 원호 반지름에 외벽 두께를 더한다.
fn boundary(shape: &Value, offset: f64) -> Result<Vec<Edge>>
{
    match shape["kind"].as_str()
    {
        Some("circle") => Ok(vec![edges::arc(edges::point(&shape["center_mm"])?,edges::positive(&shape["diameter_mm"])?/2.0+offset,0.0,360.0)]),
        Some("capsule") =>
        {
            let center = edges::point(&shape["center_mm"])?;
            let length = edges::positive(&shape["finished_length_mm"])?;
            let width = edges::positive(&shape["finished_width_mm"])?;
            if length-width < 1e-5
            {
                return Err(Error::Geometry("슬롯 전체 길이는 폭보다 최소 길이만큼 커야 합니다."));
            }
            let angle = edges::number(&shape["rotation_deg"])?;
            let start = edges::polar(center,(length-width)/2.0,angle+180.0);
            let end = edges::polar(center,(length-width)/2.0,angle);
            let axis = (end[1]-start[1]).atan2(end[0]-start[0]).to_degrees();
            Ok(edges::capsule(start,end,width/2.0+offset,axis))
        }
        Some("polygon") => Ok(edges::polygon(&edges::points(&shape["outer_mm"])?)),
        _ => Err(Error::Unsupported("지원하지 않는 기계 절삭 경계입니다.")),
    }
}
