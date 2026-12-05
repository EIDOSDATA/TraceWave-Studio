//! @brief 선택 풋프린트의 소유 객체와 실제 로컬 배치 미리보기다.

use super::{Board, Edge, COPPER, aperture, boundary, edges, id, known, records, remove};
use crate::{Error, Result};
use serde_json::{Value, json};
use std::collections::BTreeSet;

type Point = [f64;2];

pub(super) struct Selected<'a>
{
    pub owner: &'a Value,
    pub members: BTreeSet<&'a str>,
    pub placement: Placement,
}

impl<'a> Selected<'a>
{
    /// @brief 스냅샷이 실제 보유한 단일 풋프린트만 선택한다.
    pub(super) fn read(board: &'a Board<'a>, options: &Value) -> Result<Self>
    {
        let identity = options["footprint_id"].as_str().ok_or(Error::Schema("정규 풋프린트 식별자가 필요합니다."))?;
        let owner = board.footprints.iter().find(|row| row["id"] == identity)
            .ok_or(Error::Reference("선택한 풋프린트가 고정 입력에 없습니다."))?;
        let members = records(&owner["members"]).iter().map(id).collect::<Result<_>>()?;
        let placement = Placement::read(&owner["placement"])?;
        Ok(Self {owner,members,placement})
    }

    /// @brief 종속 원본은 sidecar에 남기고 선택 부품의 실제 객체만 로컬 좌표로 제공한다.
    pub(super) fn preview(&self, board: &Board<'_>, requested: Option<&Value>) -> Result<Value>
    {
        let selected = board.view_layer(requested)?;
        let geometry = records(&board.document["geometry"]);
        let scene = records(&board.scene["shapes"]);
        let shapes = geometry.iter().filter(|row| row["include_in_export"] == true
            && row["id"].as_str().is_some_and(|id| self.members.contains(id))).collect::<Vec<_>>();
        if shapes.iter().any(|row| row["kind"] != "pad")
        {
            return Err(Error::Unsupported("KiCad 풋프린트는 선택 부품이 소유한 실제 패드 형상을 지원합니다."));
        }
        let holes = board.holes.iter().filter(|row| row["id"].as_str().is_some_and(|id| self.members.contains(id)))
            .collect::<Vec<_>>();
        let apertures = records(&board.document["pcb"]["apertures"]).iter()
            .filter(|row| row["id"].as_str().is_some_and(|id| self.members.contains(id))).collect::<Vec<_>>();
        let mut primitives = Vec::new();
        let mut bounds = Bounds::default();
        let mut path = |loops: Vec<Vec<Edge>>, identity: &Value, net: &Value, fill: Option<[u8;3]>| {
            let loops = loops.into_iter().map(|row| row.into_iter().map(|edge| {
                let edge = self.placement.edge(edge);
                bounds.observe(edge);
                edge
            }).collect()).collect::<Vec<_>>();
            primitives.push(board.path(&loops,identity,selected,net,fill));
        };
        if !self.owner["placement_envelope"].is_null()
        {
            path(boundary(&self.owner["placement_envelope"],0.0)?,&self.owner["id"],&Value::Null,None);
        }
        if selected["role"] == "conductor"
        {
            let mut cutters = Vec::new();
            let mut shells = Vec::new();
            for hole in &holes
            {
                let plating = &hole["plating"];
                let bore = boundary(&hole["shape"],0.0)?;
                if plating["state"] == "plated"
                {
                    let outer = boundary(&hole["shape"],edges::positive(&plating["thickness_mm"])?)?;
                    let mut shell = outer.clone();
                    shell.extend(bore);
                    shells.push((*hole,shell));
                    cutters.push(outer);
                }
                else
                {
                    cutters.push(bore);
                }
            }
            for row in shapes.iter().filter(|row| row["layer_id"] == selected["id"])
            {
                let shape = scene.iter().find(|shape| shape["id"] == row["id"])
                    .ok_or(Error::Integrity("선택 풋프린트 패드에 봉인 형상이 없습니다."))?;
                let copper = remove(edges::shape(shape)?,cutters.iter().cloned().map(Ok))?;
                path(copper,&row["id"],&row["net_id"],Some(COPPER));
            }
            for (hole,wall) in shells
            {
                path(wall,&hole["id"],&hole["plating"]["net_id"],Some(COPPER));
            }
        }
        else
        {
            for row in apertures.iter().filter(|row| row["artwork_layer_id"] == selected["id"])
            {
                let opening = aperture(board.document,row)?;
                path(boundary(&opening,0.0)?,&row["id"],&Value::Null,Some([125,182,160]));
            }
        }
        for row in &holes
        {
            path(boundary(&row["shape"],0.0)?,&row["id"],&Value::Null,None);
        }
        let label = format!("{} / 부품 로컬 좌표 / 1:1",self.owner["name"].as_str().unwrap_or_default());
        let page = super::preview_page(bounds.rect(),&label,primitives);
        Ok(json!({"pages":[page],"summary":{"project_name":board.document["metadata"]["name"],"page_count":1,
                "shape_count":geometry.iter().filter(|row| row["include_in_export"] == true).count(),
                "layer_count":records(&board.document["stackup"]).len()},
            "omissions":self.omissions(board),"pcb_preview":{"view_layer_id":selected["id"],"layers":board.layer_mapping(),
                "holes":holes,"cutouts":[],"footprints":[self.owner],"names":board.names,
                "coordinate_policy":"footprint_local_mm_y_up_no_mirror","scale":1,
                "scope":"source_geometry_preview; recipient_refill_and_file_readback_not_yet_performed"}}))
    }

    /// @brief 제외 객체의 당시 원본 이름과 현재 선택에서의 제외 사유를 함께 보존한다.
    pub(super) fn omissions(&self, board: &Board<'_>) -> Vec<Value>
    {
        let geom = records(&board.document["geometry"]).iter().filter(|row| row["include_in_export"] == true);
        let footprints = board.footprints.iter().filter(|row| row["id"] != self.owner["id"]);
        let sources = geom.chain(records(&board.document["pcb"]["holes"]))
            .chain(records(&board.document["board"]["cutouts"])).chain(footprints)
            .chain(records(&board.document["pcb"]["apertures"])).chain(records(&board.document["pcb"]["keepouts"]))
            .chain(std::iter::once(&board.document["board"]));
        let display = records(&board.scene["shapes"]).iter().chain(std::iter::once(&board.scene["board"]));
        let mut result = board.omissions.clone();
        for row in sources.filter(|row| !row["id"].as_str().is_some_and(|id| self.members.contains(id)))
        {
            let item = display.clone().find(|shape| shape["id"] == row["id"]);
            let name = row["name"].as_str();
            let state = if name.is_some() {"stored"} else {item.map_or("unresolved",|shape| shape["name_state"].as_str().unwrap_or("unresolved"))};
            let label = name.or_else(|| item.and_then(|shape| shape["label"].as_str())).unwrap_or("원본 항목 (이름 확인 불가)");
            result.push(json!({"id":row["id"],"reason":"outside_selected_footprint",
                "reason_label":"선택한 부품 밖의 객체로 파일에서 제외; 원문은 sidecar에 보존",
                "name":name,"name_state":state,"label":label}));
        }
        result
    }
}

/// @brief 원본 세계 좌표에서 KiCad 부품 로컬 좌표로 변환하는 한 번의 역배치다.
#[derive(Clone,Copy)]
pub(super) struct Placement
{
    pub center: Point,
    pub angle: f64,
    sin: f64,
    cos: f64,
}

impl Placement
{
    pub(super) const BOARD: Self = Self {center:[0.0,0.0],angle:0.0,sin:0.0,cos:1.0};

    pub(super) fn read(raw: &Value) -> Result<Self>
    {
        let center = edges::point(&raw["origin_mm"])?;
        let angle = known(&raw["rotation_deg"])?;
        let (sin,cos) = angle.to_radians().sin_cos();
        Ok(Self {center,angle,sin,cos})
    }

    pub(super) fn point(self, [x,y]: Point) -> Point
    {
        let dx = x-self.center[0];
        let dy = y-self.center[1];
        [dx*self.cos+dy*self.sin,-dx*self.sin+dy*self.cos]
    }

    fn edge(self, edge: Edge) -> Edge
    {
        match edge
        {
            Edge::Line {start,end} => Edge::Line {start:self.point(start),end:self.point(end)},
            Edge::Arc {center,radius,start,sweep} => Edge::Arc {center:self.point(center),radius,start:start-self.angle,sweep},
        }
    }
}

#[derive(Default)]
struct Bounds(Option<[f64;4]>);

impl Bounds
{
    /// @brief 로컬 뷰에 1 mm 여백을 놓고 원호는 원 전체 반경을 포함한다.
    fn observe(&mut self, edge: Edge)
    {
        let [a,b] = match edge
        {
            Edge::Line {start,end} => [start,end],
            Edge::Arc {center:[x,y],radius,..} => [[x-radius,y-radius],[x+radius,y+radius]],
        };
        let existing = self.0.get_or_insert([a[0],a[1],a[0],a[1]]);
        for [x,y] in [a,b]
        {
            *existing = [existing[0].min(x),existing[1].min(y),existing[2].max(x),existing[3].max(y)];
        }
    }

    fn rect(self) -> [f64;4]
    {
        self.0.map_or([-1.0,-1.0,1.0,1.0],|[x,y,right,top]| [x-1.0,y-1.0,right+1.0,top+1.0])
    }
}
