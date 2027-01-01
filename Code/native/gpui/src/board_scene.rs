//! @brief 기판과 후보의 공통 도형을 밀리미터 좌표에서 평면으로 표시한다.

use gpui::{Bounds, Div, Pixels, Point, Role, Window, canvas, div, point, prelude::*, px, rgb};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use tracewave_core::BoardDrawing;
use uuid::Uuid;

use crate::workspace::label;
use crate::workspace::stroke;

mod additions;
mod endpoints;
mod terminals;
mod viewport;
pub(crate) use viewport::Viewport;
pub(crate) use endpoints::{Anchor, Curve, Endpoint, EndpointPreview, PickedPoint, SnapPointer, SnapTargets};
use endpoints::Path;

pub(crate) type Coordinate = [f64;2];

struct Outline
{
    vertices: Vec<Coordinate>,
    width_mm: f64,
    color: u32,
    entity: Option<Uuid>,
    pick_interior: bool,
}

/// @brief 저장 적층에서 읽은 도체층의 화면 표시 항목이다.
pub(crate) struct DrawingLayer
{
    pub id: Uuid,
    pub name: String,
}

/// @brief 저장 개정과 분리된 평면 보기의 표시 상태다.
#[derive(Clone,Default)]
pub(crate) struct LayerVisibility
{
    pub hidden_layers: BTreeSet<Uuid>,
    pub hide_board: bool,
}

pub(crate) struct Drawing
{
    outlines: Vec<Outline>,
    board: bool,
    pub(crate) board_name: Option<String>,
    pub shape_count: usize,
    pub omissions: Vec<String>,
    extent: [Coordinate;2],
    names: BTreeMap<Uuid,String>,
    entities: Vec<Uuid>,
    entity_layers: BTreeMap<Uuid,Vec<Uuid>>,
    paths: BTreeMap<Uuid,Path>,
    pub layers: Vec<DrawingLayer>,
}

pub(crate) struct Projection
{
    anchor: Point<Pixels>,
    center: Coordinate,
    pub scale: f64,
}

pub(crate) fn comparison_drawing(before: &Value, after: &Value, show_before: bool) -> Div
{
    comparison_drawing_named(before,after,show_before,"sweep-adoption-scene")
}

/// @brief 두 실제 장면을 공통 배율과 작업 고유 접근성 ID로 표시한다.
pub(crate) fn comparison_drawing_named(before: &Value, after: &Value, show_before: bool, id: &'static str) -> Div
{
    comparison_with_additions(before, after, show_before, id, &[])
}

/// @brief 생성 목록에서 이번에 추가된 형상만 표시하며 기준 장면과 공통 축척을 보존한다.
pub(crate) fn comparison_with_additions(
    before: &Value, after: &Value, show_before: bool, id: &'static str, generated: &[Value],
) -> Div
{
    let before = Drawing::from_scene(before);
    let after = Drawing::from_scene(after);
    let limits = limits(before.outlines.iter().chain(&after.outlines));
    let (mut selected, heading, markers) = if show_before
    {
        (before, "기준 도형", Vec::new())
    }
    else
    {
        let markers = additions::bounds(&before, &after, generated);
        (after, "후보 도형", markers)
    };
    let mut description = format!("{heading} · 도형 {}개 · 단위 mm", selected.shape_count);
    if !markers.is_empty()
    {
        description.push_str(&format!(" · 새 도체 모서리 표시 {}개", markers.len()));
    }
    let count = markers.len();
    let board = selected.board;
    let omissions = std::mem::take(&mut selected.omissions);
    let mut pane = div().w_full().flex().flex_col().gap_2()
        .child(div().id(id).accessibility_id(id)
            .role(Role::Image).aria_label(description).w_full().h(px(232.)).overflow_hidden()
            .border_1().border_color(rgb(0xd0d8e3)).bg(rgb(0xffffff))
            .child(canvas(|_,_,_| {},move |bounds,_,window,_| {
                let projection = Projection::fit(bounds, limits, 1.0);
                selected.paint(window, &projection, None, &LayerVisibility::default());
                additions::paint(window, &projection, &markers);
            }).size_full()));
    if count > 0
    {
        pane = pane.child(label("comparison-generated-markers", format!("새 도체 {count}개 · 네 모서리 표시"))
            .text_color(rgb(0x005d70)));
    }
    if !board
    {
        pane = pane.child(label("sweep-adoption-board-missing","기판 외곽 미기록".to_owned()));
    }
    for (index,message) in omissions.into_iter().enumerate()
    {
        pane = pane.child(div().id(format!("sweep-adoption-scene-omission-{index}")).role(Role::Label).aria_value(message.clone()).child(message));
    }
    pane
}

impl Drawing
{
    pub(crate) fn from_scene(scene: &Value) -> Self
    {
        let mut outlines = Vec::new();
        let mut omissions = array(&scene["omissions"]).iter().filter_map(|row| row["message"].as_str())
            .map(str::to_owned).collect::<Vec<_>>();
        let board = &scene["board"];
        let border = match board["kind"].as_str()
        {
            Some("circle") => xy(&board["center"]).zip(scalar(&board["radius"]))
                .map(|(center,radius)| arc(center,radius,0.0,360.0)),
            Some("polygon") => path(&board["outer"]).map(closed),
            _ => scalar(&board["width"]).zip(scalar(&board["height"])).map(|(width,height)| {
                vec![[0.0,0.0],[width,0.0],[width,height],[0.0,height],[0.0,0.0]]
            }),
        };
        let board_name = board["label"].as_str().map(str::to_owned);
        let board = border.is_some();
        outlines.extend(border.map(|vertices| Outline {vertices,width_mm:0.0,color:0x517491,entity:None,pick_interior:false}));
        let mut shape_count = 0;
        let mut names = BTreeMap::new();
        let mut entity_layers = BTreeMap::new();
        let mut paths = BTreeMap::new();
        let mut entities = Vec::new();
        for row in array(&scene["shapes"])
        {
            if append_shape(row,&mut outlines).is_some()
            {
                shape_count += 1;
                if let Some(id) = shape_id(row)
                {
                    entities.push(id);
                    if let Some(path) = Path::from_row(row)
                    {
                        paths.insert(id, path);
                    }
                    if let Some(name) = row["label"].as_str()
                    {
                        names.insert(id,name.to_owned());
                    }
                    let span = array(&row["span_layer_ids"]).iter().filter_map(identifier).collect::<Vec<_>>();
                    let layers = if span.is_empty()
                    {
                        identifier(&row["layer_id"]).into_iter().collect()
                    }
                    else
                    {
                        span
                    };
                    if !layers.is_empty()
                    {
                        entity_layers.insert(id,layers);
                    }
                }
            }
            else
            {
                let label = row["label"].as_str().unwrap_or("도형");
                omissions.push(format!("{label}의 투영 좌표가 유효하지 않습니다."));
            }
        }
        for row in array(&scene["pcb_features"])
        {
            if append_pcb_feature(row,&mut outlines).is_some()
            {
                shape_count += 1;
            }
            else if let Some(message) = row["diagnostic"]["message_ko"].as_str()
            {
                omissions.push(message.to_owned());
            }
        }
        let markers = &scene["port_markers"];
        if let Some(rows) = markers.as_array()
        {
            for row in rows
            {
                append_port(row,&mut outlines);
            }
        }
        else
        {
            append_port(&scene["port_marker"],&mut outlines);
        }
        let extent = limits(outlines.iter());
        let layers = array(&scene["layers"]).iter().filter(|row| row["role"] == "conductor")
            .filter_map(|row| Some(DrawingLayer {id:identifier(&row["id"])?, name:row["label"].as_str()?.to_owned()}))
            .collect();
        Self {outlines,board,board_name,shape_count,omissions,extent,names,entities,entity_layers,paths,layers}
    }

    /// @brief 공통 투영을 읽을 수 없는 개정은 선 도체와 기판 외곽의 정상 표시를 유지한다.
    pub(crate) fn from_board(board: &BoardDrawing, reason: String) -> Self
    {
        let mut outlines = vec![Outline {vertices:board.outline_mm.clone(),width_mm:0.0,color:0x517491,entity:None,pick_interior:false}];
        outlines.extend(board.conductors.iter().map(|row| Outline {vertices:vec![row.start_mm,row.end_mm],
            width_mm:row.width_mm,color:0xa86621,entity:Some(row.id),pick_interior:false}));
        let extent = limits(outlines.iter());
        let names = board.conductors.iter().map(|row| (row.id,row.name.clone())).collect();
        let entities = board.conductors.iter().map(|row| row.id).collect();
        Self {outlines,board:!board.outline_mm.is_empty(),board_name:None,shape_count:board.conductors.len(),omissions:vec![reason],extent,names,entities,
            entity_layers:BTreeMap::new(),paths:BTreeMap::new(),layers:Vec::new()}
    }

    /// @brief 현재 도형을 그릴 때와 클릭 좌표를 해석할 때 같은 투영을 사용한다.
    pub(crate) fn projection(&self, bounds: Bounds<Pixels>, zoom: f64) -> Projection
    {
        Projection::fit(bounds,self.extent,zoom)
    }

    pub(crate) fn name(&self, id: Uuid) -> Option<&str>
    {
        self.names.get(&id).map(String::as_str)
    }

    /// @brief 층을 숨겨도 구속과 후보에서 원래 프로젝트의 도형 순번을 유지한다.
    pub(crate) fn entity_number(&self, id: Uuid) -> Option<usize>
    {
        self.entities.iter().position(|other| *other == id).map(|index| index + 1)
    }

    pub(crate) fn has_entity(&self, id: Uuid) -> bool
    {
        self.entities.contains(&id)
    }

    /// @brief 도형 탐색기와 순차 선택이 같은 표시 순서와 비아 범위를 사용한다.
    pub(crate) fn visible_entities<'a>(&'a self, visibility: &'a LayerVisibility) -> impl Iterator<Item = Uuid> + Clone + 'a
    {
        self.entities.iter().copied().filter(|id| self.shows_entity(*id, visibility))
    }

    /// @brief 보이는 다음 도형을 고르고 끝에서는 처음으로 돌아간다.
    pub(crate) fn next_visible_entity(&self, selected: Option<Uuid>, visibility: &LayerVisibility) -> Option<Uuid>
    {
        let mut choices = self.visible_entities(visibility);
        let first = choices.clone().next();
        choices.find(|id| Some(*id) == selected).and_then(|_| choices.next()).or(first)
    }

    /// @brief 실제로 그린 경계와 패드 내부에서 현재 보이는 도형을 찾는다.
    pub(crate) fn entity_at(&self, projection: &Projection, position: Point<Pixels>, visibility: &LayerVisibility) -> Option<Uuid>
    {
        let mut candidates = self.outlines.iter().rev().filter_map(|outline| {
            let id = outline.entity?;
            self.shows_entity(id,visibility).then_some((id,outline))
        });
        candidates.clone().find(|(_,outline)| outline.near(projection,position)).map(|(id,_)| id)
            .or_else(|| candidates.find(|(_,outline)| outline.contains(projection,position)).map(|(id,_)| id))
    }

    pub(crate) fn has_board(&self) -> bool
    {
        self.board
    }

    /// @brief 비아는 걸친 도체층 중 하나라도 표시될 때 평면에서 보인다.
    pub(crate) fn shows_entity(&self, entity: Uuid, visibility: &LayerVisibility) -> bool
    {
        self.entity_layers.get(&entity).is_none_or(|layers| layers.iter().any(|layer| !visibility.hidden_layers.contains(layer)))
    }

    pub(crate) fn visible_shape_count(&self, visibility: &LayerVisibility) -> usize
    {
        let hidden = self.entity_layers.keys().filter(|id| !self.shows_entity(**id,visibility)).count();
        self.shape_count - hidden
    }

    /// @brief 단자 초안과 기본 도면은 같은 기판 및 숨김 층 기준으로 윤곽을 거른다.
    fn visible_outlines<'a>(&'a self, visibility: &'a LayerVisibility) -> impl Iterator<Item = &'a Outline> + Clone + 'a
    {
        self.outlines.iter().enumerate().filter(move |(index, outline)|
        {
            if *index == 0 && self.board && visibility.hide_board
            {
                return false;
            }
            outline.entity.is_none_or(|id| self.shows_entity(id, visibility))
        }).map(|(_, outline)| outline)
    }

    /// @brief 일반 편집에서는 현재 선택 도형을 마지막에 그린다.
    pub(crate) fn paint(&self, window: &mut Window, projection: &Projection, selected: Option<Uuid>, visibility: &LayerVisibility)
    {
        let visible = self.visible_outlines(visibility);
        if let Some(id) = selected
        {
            for outline in visible.clone().filter(|outline| outline.entity != Some(id))
            {
                outline.paint(window,projection,outline.color);
            }
            for outline in visible.filter(|outline| outline.entity == Some(id))
            {
                outline.paint(window,projection,0x136bc6);
            }
        }
        else
        {
            for outline in visible
            {
                outline.paint(window,projection,outline.color);
            }
        }
    }
}

/// @brief 코어가 검토한 절삭, 완성 홀, 슬롯과 제조 개구의 실제 경계를 그린다.
fn append_pcb_feature(row: &Value, outlines: &mut Vec<Outline>) -> Option<()>
{
    let shape = &row["shape_mm"];
    let color = match row["kind"].as_str()?
    {
        "hole" | "cutout" => 0x3a4a5b,
        "aperture" => 0x198064,
        _ => 0x8b4176,
    };
    let mut add = |vertices| outlines.push(Outline {vertices,width_mm:0.0,color,entity:None,pick_interior:false});
    match shape["kind"].as_str()?
    {
        "circle" => add(arc(xy(&shape["center_mm"])?,scalar(&shape["diameter_mm"])?/2.0,0.0,360.0)),
        "polygon" =>
        {
            add(closed(path(&shape["outer_mm"])?));
            for hole in array(&shape["holes_mm"])
            {
                add(closed(path(hole)?));
            }
        }
        "rectangle" => add(rectangle(xy(&shape["center_mm"])?,xy(&shape["size_mm"])?,scalar(&shape["rotation_deg"])?)),
        "capsule" =>
        {
            let [x,y] = xy(&shape["center_mm"])?;
            let angle = scalar(&shape["rotation_deg"])?;
            let radius = scalar(&shape["finished_width_mm"])?/2.0;
            let distance = scalar(&shape["finished_length_mm"])?/2.0-radius;
            let (sin,cos) = angle.to_radians().sin_cos();
            let points = arc([x+distance*cos,y+distance*sin],radius,angle-90.0,180.0).into_iter()
                .chain(arc([x-distance*cos,y-distance*sin],radius,angle+90.0,180.0)).collect();
            add(closed(points));
        }
        _ => return None,
    }
    Some(())
}

fn rectangle(center: Coordinate, size: Coordinate, angle: f64) -> Vec<Coordinate>
{
    let (sin,cos) = angle.to_radians().sin_cos();
    let [x,y] = [size[0]/2.0,size[1]/2.0];
    [[-x,-y],[x,-y],[x,y],[-x,y],[-x,-y]].into_iter()
        .map(|[x,y]| [center[0]+x*cos-y*sin,center[1]+x*sin+y*cos]).collect()
}

fn append_shape(row: &Value, outlines: &mut Vec<Outline>) -> Option<()>
{
    let color = match (row["role"].as_str(),row["kind"].as_str())
    {
        (Some("ground"),_) => 0x68849f,
        (Some("feed"),_) => 0xa45621,
        (Some("keepout"),_) => 0x8b4176,
        (_,Some("line_path")) => 0xa86621,
        _ => 0x1264a8,
    };
    let entity = shape_id(row);
    let pick_interior = row["kind"] == "pad";
    let mut add = |vertices,width_mm| outlines.push(Outline {vertices,width_mm,color,entity,pick_interior});
    match row["kind"].as_str()?
    {
        "line_path" | "arc_path" => add(Curve::from_row(row)?.vertices(), scalar(&row["width"])?),
        "planar_region" =>
        {
            let outer = closed(path(&row["outer"])?);
            let holes = array(&row["holes"]).iter().map(|hole| path(hole).map(closed)).collect::<Option<Vec<_>>>()?;
            add(outer,0.0);
            for hole in holes
            {
                add(hole,0.0);
            }
        }
        "pad" =>
        {
            let center = xy(&row["center"])?;
            let [width,height] = xy(&row["size"])?;
            if row["pad_shape"] == "circle"
            {
                add(arc(center,width/2.0,0.0,360.0),0.0);
            }
            else
            {
                add(rectangle(center,[width,height],scalar(&row["rotation"])?),0.0);
            }
        }
        "via" =>
        {
            let center = xy(&row["center"])?;
            let inner = scalar(&row["finished_hole_diameter"])?/2.0;
            let outer = scalar(&row["tool_hole_diameter"]);
            add(arc(center,inner,0.0,360.0),0.0);
            if let Some(tool) = outer.filter(|diameter| *diameter/2.0 > inner)
            {
                add(arc(center,tool/2.0,0.0,360.0),0.0);
            }
        }
        _ => return None,
    }
    Some(())
}

fn shape_id(row: &Value) -> Option<Uuid>
{
    identifier(&row["id"])
}

fn identifier(value: &Value) -> Option<Uuid>
{
    value.as_str().and_then(|text| Uuid::parse_str(text).ok())
}

fn append_port(row: &Value, outlines: &mut Vec<Outline>)
{
    if let Some([x,y]) = xy(&row["point_mm"])
    {
        let mark = 0.22;
        for vertices in [vec![[x-mark,y],[x+mark,y]],vec![[x,y-mark],[x,y+mark]]]
        {
            outlines.push(Outline {vertices,width_mm:0.0,color:0x8b4176,entity:None,pick_interior:false});
        }
    }
}

fn xy(value: &Value) -> Option<Coordinate>
{
    Some([scalar(&value[0])?,scalar(&value[1])?])
}

fn scalar(value: &Value) -> Option<f64>
{
    value.as_f64().filter(|value| value.is_finite())
}

fn path(value: &Value) -> Option<Vec<Coordinate>>
{
    value.as_array()?.iter().map(xy).collect()
}

fn closed(mut vertices: Vec<Coordinate>) -> Vec<Coordinate>
{
    if let Some(first) = vertices.first().copied() && vertices.last() != Some(&first)
    {
        vertices.push(first);
    }
    vertices
}

fn arc(center: Coordinate, radius: f64, start: f64, sweep: f64) -> Vec<Coordinate>
{
    let steps = (sweep.abs()/4.0).ceil().clamp(1.0,180.0) as usize;
    (0..=steps).map(|index| {
        let angle = (start+sweep*index as f64/steps as f64).to_radians();
        [center[0]+angle.cos()*radius,center[1]+angle.sin()*radius]
    }).collect()
}

fn limits<'a>(outlines: impl Iterator<Item=&'a Outline>) -> [Coordinate;2]
{
    outlines.fold([[0.0;2];2], |mut bounds, outline| {
        let radius = outline.width_mm/2.0;
        for &[x,y] in &outline.vertices
        {
            bounds[0][0] = bounds[0][0].min(x-radius);
            bounds[0][1] = bounds[0][1].min(y-radius);
            bounds[1][0] = bounds[1][0].max(x+radius);
            bounds[1][1] = bounds[1][1].max(y+radius);
        }
        bounds
    })
}

impl Projection
{
    pub(crate) fn fit(bounds: Bounds<Pixels>, [min,max]: [Coordinate;2], zoom: f64) -> Self
    {
        let center = [(min[0]+max[0])/2.0,(min[1]+max[1])/2.0];
        let width = f64::from((bounds.size.width-px(32.0)).max(px(1.0)));
        let height = f64::from((bounds.size.height-px(32.0)).max(px(1.0)));
        let scale = (width/(max[0]-min[0]).max(1.0)).min(height/(max[1]-min[1]).max(1.0))*zoom;
        Self {anchor:bounds.center(),center,scale}
    }

    pub(crate) fn apply(&self, [x,y]: Coordinate) -> Point<Pixels>
    {
        point(self.anchor.x+px(((x-self.center[0])*self.scale) as f32),self.anchor.y-px(((y-self.center[1])*self.scale) as f32))
    }
}

impl Outline
{
    fn near(&self, projection: &Projection, position: Point<Pixels>) -> bool
    {
        let tolerance = ((self.width_mm*projection.scale).clamp(1.4,240.0)*0.5).max(4.0);
        self.vertices.windows(2).any(|pair| {
            let start = projection.apply(pair[0]);
            let end = projection.apply(pair[1]);
            line_distance(position,start,end) <= tolerance
        })
    }

    fn contains(&self, projection: &Projection, position: Point<Pixels>) -> bool
    {
        if !self.pick_interior
        {
            return false;
        }
        let mut inside = false;
        let x = f64::from(position.x);
        let y = f64::from(position.y);
        for pair in self.vertices.windows(2)
        {
            let a = projection.apply(pair[0]);
            let b = projection.apply(pair[1]);
            let (ax,ay) = (f64::from(a.x),f64::from(a.y));
            let (bx,by) = (f64::from(b.x),f64::from(b.y));
            if (ay > y) != (by > y) && x < ax + (y - ay)*(bx - ax)/(by - ay)
            {
                inside = !inside;
            }
        }
        inside
    }

    fn paint(&self, window: &mut Window, projection: &Projection, color: u32)
    {
        let width = px((self.width_mm*projection.scale).clamp(1.4,240.0) as f32);
        stroke(window,self.vertices.iter().map(|point| projection.apply(*point)),width,rgb(color).into());
    }
}

fn line_distance(p: Point<Pixels>, a: Point<Pixels>, b: Point<Pixels>) -> f64
{
    let dx = f64::from(b.x - a.x);
    let dy = f64::from(b.y - a.y);
    let x = f64::from(p.x - a.x);
    let y = f64::from(p.y - a.y);
    let fraction = (x * dx + y * dy) / (dx * dx + dy * dy);
    let t = if fraction.is_finite() { fraction.clamp(0., 1.) } else { 0. };
    (x - t * dx).hypot(y - t * dy)
}

fn array(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// @brief 번호 대신 저장된 층 ID로 표시를 바꾸고 비아는 연결한 층 범위를 사용한다.
#[cfg(test)]
mod tests
{
    use super::{Drawing, LayerVisibility};
    use serde_json::json;
    use uuid::Uuid;

    #[test]
    fn visibility_keeps_via_until_its_last_layer_is_hidden()
    {
        let top = Uuid::from_u128(1);
        let bottom = Uuid::from_u128(2);
        let track = Uuid::from_u128(3);
        let via = Uuid::from_u128(4);
        let scene = json!({
            "board":{"width":15.0,"height":10.0},
            "layers":[{"id":top,"label":"상부 도체","role":"conductor"},
                {"id":bottom,"label":"하부 도체","role":"conductor"}],
            "shapes":[{"id":track,"kind":"line_path","layer_id":top,"start":[1.0,2.0],"end":[4.0,2.0],"width":0.3},
                {"id":via,"kind":"via","layer_id":top,"span_layer_ids":[top,bottom],"center":[4.0,2.0],"finished_hole_diameter":0.5}]
        });
        let drawing = Drawing::from_scene(&scene);
        let mut visibility = LayerVisibility::default();
        assert_eq!(drawing.visible_shape_count(&visibility),2);
        assert_eq!(drawing.visible_entities(&visibility).collect::<Vec<_>>(), [track, via]);

        visibility.hidden_layers.insert(top);
        assert!(!drawing.shows_entity(track,&visibility));
        assert!(drawing.shows_entity(via,&visibility));
        assert_eq!(drawing.visible_shape_count(&visibility),1);
        assert_eq!(drawing.visible_entities(&visibility).collect::<Vec<_>>(), [via]);
        assert!(drawing.has_board());

        visibility.hidden_layers.insert(bottom);
        assert!(!drawing.shows_entity(via,&visibility));
        assert_eq!(drawing.visible_shape_count(&visibility),0);
        assert_eq!(drawing.visible_entities(&visibility).next(), None);

        visibility.hidden_layers.remove(&top);
        assert!(drawing.shows_entity(track,&visibility));
        assert!(drawing.shows_entity(via,&visibility));
        assert_eq!(drawing.visible_shape_count(&visibility),2);
    }

    #[test]
    fn endpoint_prefers_same_layer_then_visible_grid()
    {
        use super::Endpoint;
        use gpui::{Bounds, point, px, size};

        let upper = Uuid::from_u128(10);
        let lower = Uuid::from_u128(11);
        let source = Uuid::from_u128(12);
        let drawing = Drawing::from_scene(&json!({
            "board":{"width":15.0,"height":10.0},
            "shapes":[{"id":source,"kind":"line_path","layer_id":upper,"start":[1.0,2.0],
                "end":[4.0,2.0],"width":0.3,"endpoint_mask":2},
                {"id":Uuid::from_u128(13),"kind":"line_path","layer_id":upper,
                    "start":[6.2,2.1],"end":[12.0,2.0],"width":0.3},
                {"id":Uuid::from_u128(14),"kind":"line_path","layer_id":lower,
                    "start":[6.1,2.0],"end":[8.1,4.0],"width":0.3}]
        }));
        let projection = drawing.projection(Bounds::new(point(px(0.),px(0.)),size(px(300.),px(300.))),1.0);
        assert!(drawing.endpoint_at(source,&projection,projection.apply([1.0,2.0])).is_none());
        assert!(matches!(drawing.endpoint_at(source,&projection,projection.apply([4.0,2.0])),Some(Endpoint::End)));

        let pointer = projection.apply([6.1,2.0]);
        let snapped = drawing.endpoint_preview(source,Endpoint::End,&projection,pointer,true).unwrap();
        assert_eq!(snapped.target,[6.2,2.1]);
        let free = drawing.endpoint_preview(source,Endpoint::End,&projection,pointer,false).unwrap();
        assert!((free.target[0] - 6.1).abs() < 1e-6);

        let grid = drawing.endpoint_preview(source,Endpoint::End,&projection,projection.apply([8.1,4.0]),true).unwrap();
        assert_eq!(grid.target,[8.0,4.0]);
    }

    #[test]
    fn midpoint_and_tangent_follow_the_recorded_geometry()
    {
        use super::{Anchor, Endpoint, SnapTargets};
        use gpui::{Bounds, point, px, size};

        let layer = Uuid::from_u128(20);
        let line = Uuid::from_u128(21);
        let arc = Uuid::from_u128(22);
        let drawing = Drawing::from_scene(&json!({
            "board":{"width":15.0,"height":10.0},
            "shapes":[{"id":line,"kind":"line_path","layer_id":layer,
                "start":[2.0,2.0],"end":[10.0,4.0],"width":0.3},
                {"id":arc,"kind":"arc_path","layer_id":layer,"center":[8.0,6.0],
                    "radius":2.0,"start_angle":0.0,"sweep_angle":90.0,"width":0.3}]
        }));
        let projection = drawing.projection(Bounds::new(point(px(0.),px(0.)),size(px(300.),px(300.))),1.0);
        let targets = SnapTargets { snapping: false, constraints: true };
        let pick = drawing.pick_point(&projection,projection.apply([6.1,3.0]),targets,Some(layer),None,|_|true);
        assert_eq!(pick.position,[6.0,3.0]);
        assert!(matches!(pick.anchor,Some(Anchor::Midpoint { id }) if id == line));

        let tangent = drawing.tangent_point(arc,Endpoint::Start,&projection,projection.apply([10.1,8.0])).unwrap();
        assert_eq!(tangent[0],10.0);
        assert!((tangent[1] - 8.0).abs() < 1e-6);
        assert!(drawing.tangent_point(arc,Endpoint::Start,&projection,projection.apply([11.0,9.0])).is_none());
        assert!(drawing.tangent_point(line,Endpoint::Start,&projection,projection.apply([2.0,5.0])).is_none());
    }

    #[test]
    fn visible_arc_edges_and_pad_centers_are_selectable()
    {
        use gpui::{Bounds, point, px, size};

        let upper = Uuid::from_u128(5);
        let lower = Uuid::from_u128(6);
        let arc = Uuid::from_u128(7);
        let pad = Uuid::from_u128(8);
        let drawing = Drawing::from_scene(&json!({
            "board":{"width":15.0,"height":10.0},
            "shapes":[{"id":arc,"kind":"arc_path","layer_id":upper,"center":[6.0,5.0],
                "radius":2.0,"start_angle":0.0,"sweep_angle":180.0,"width":0.3},
                {"id":pad,"kind":"pad","layer_id":lower,"pad_shape":"rectangle",
                    "center":[11.0,3.0],"size":[3.0,3.0],"rotation":0.0}]
        }));
        let projection = drawing.projection(Bounds::new(point(px(0.),px(0.)),size(px(300.),px(300.))),1.0);
        let mut visibility = LayerVisibility::default();

        assert_eq!(drawing.entity_at(&projection,projection.apply([8.0,5.0]),&visibility),Some(arc));
        assert_eq!(drawing.entity_at(&projection,projection.apply([6.0,5.0]),&visibility),None);
        assert_eq!(drawing.entity_at(&projection,projection.apply([11.0,3.0]),&visibility),Some(pad));
        assert_eq!(drawing.next_visible_entity(Some(arc),&visibility),Some(pad));

        visibility.hidden_layers.insert(upper);
        assert_eq!(drawing.entity_at(&projection,projection.apply([8.0,5.0]),&visibility),None);
        assert_eq!(drawing.next_visible_entity(Some(pad),&visibility),Some(pad));
    }
}
