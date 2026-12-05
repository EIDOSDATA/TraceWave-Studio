//! @brief 기판과 후보의 공통 도형을 밀리미터 좌표에서 평면으로 표시한다.

use gpui::{Bounds, Div, Pixels, Point, Role, Window, canvas, div, point, prelude::*, px, rgb};
use serde_json::Value;
use std::collections::BTreeMap;
use tracewave_core::BoardDrawing;
use uuid::Uuid;

use crate::workspace::label;
use crate::workspace::stroke;

type Coordinate = [f64;2];

struct Outline
{
    vertices: Vec<Coordinate>,
    width_mm: f64,
    color: u32,
    entity: Option<Uuid>,
}

pub(crate) struct Drawing
{
    outlines: Vec<Outline>,
    board: bool,
    pub shape_count: usize,
    pub omissions: Vec<String>,
    extent: [Coordinate;2],
    names: BTreeMap<Uuid,String>,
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
    let before = Drawing::from_scene(before);
    let after = Drawing::from_scene(after);
    let limits = limits(before.outlines.iter().chain(&after.outlines));
    let mut selected = if show_before {before} else {after};
    let heading = if show_before {"기준 도형"} else {"후보 도형"};
    let description = format!("{heading} · 도형 {}개 · 단위 mm",selected.shape_count);
    let board = selected.board;
    let omissions = std::mem::take(&mut selected.omissions);
    let mut pane = div().w_full().flex().flex_col().gap_2()
        .child(div().id(id).accessibility_id(id)
            .role(Role::Image).aria_label(description).w_full().h(px(232.)).overflow_hidden()
            .border_1().border_color(rgb(0xd0d8e3)).bg(rgb(0xffffff))
            .child(canvas(|_,_,_| {},move |bounds,_,window,_| {
                selected.paint(window,Projection::fit(bounds,limits,1.0),None);
            }).size_full()));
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
        let board = border.is_some();
        outlines.extend(border.map(|vertices| Outline {vertices,width_mm:0.0,color:0x517491,entity:None}));
        let mut shape_count = 0;
        let mut names = BTreeMap::new();
        for row in array(&scene["shapes"])
        {
            if append_shape(row,&mut outlines).is_some()
            {
                shape_count += 1;
                if let Some(id) = shape_id(row) && let Some(name) = row["label"].as_str()
                {
                    names.insert(id,name.to_owned());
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
        Self {outlines,board,shape_count,omissions,extent,names}
    }

    /// @brief 공통 투영을 읽을 수 없는 개정은 선 도체와 기판 외곽의 정상 표시를 유지한다.
    pub(crate) fn from_board(board: &BoardDrawing, reason: String) -> Self
    {
        let mut outlines = vec![Outline {vertices:board.outline_mm.clone(),width_mm:0.0,color:0x517491,entity:None}];
        outlines.extend(board.conductors.iter().map(|row| Outline {vertices:vec![row.start_mm,row.end_mm],
            width_mm:row.width_mm,color:0xa86621,entity:Some(row.id)}));
        let extent = limits(outlines.iter());
        let names = board.conductors.iter().map(|row| (row.id,row.name.clone())).collect();
        Self {outlines,board:!board.outline_mm.is_empty(),shape_count:board.conductors.len(),omissions:vec![reason],extent,names}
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

    pub(crate) fn paint(&self, window: &mut Window, projection: Projection, selected: Option<Uuid>)
    {
        if let Some(id) = selected
        {
            for outline in self.outlines.iter().filter(|outline| outline.entity != Some(id))
            {
                outline.paint(window,&projection,outline.color);
            }
            for outline in self.outlines.iter().filter(|outline| outline.entity == Some(id))
            {
                outline.paint(window,&projection,0x136bc6);
            }
        }
        else
        {
            for outline in &self.outlines
            {
                outline.paint(window,&projection,outline.color);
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
    let mut add = |vertices| outlines.push(Outline {vertices,width_mm:0.0,color,entity:None});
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
    let mut add = |vertices,width_mm| outlines.push(Outline {vertices,width_mm,color,entity});
    match row["kind"].as_str()?
    {
        "line_path" => add(vec![xy(&row["start"])?,xy(&row["end"])?],scalar(&row["width"])?),
        "arc_path" =>
        {
            add(arc(xy(&row["center"])?,scalar(&row["radius"])?,scalar(&row["start_angle"])?,
                scalar(&row["sweep_angle"])?),scalar(&row["width"])?)
        }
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
    row["id"].as_str().and_then(|text| Uuid::parse_str(text).ok())
}

fn append_port(row: &Value, outlines: &mut Vec<Outline>)
{
    if let Some([x,y]) = xy(&row["point_mm"])
    {
        let mark = 0.22;
        for vertices in [vec![[x-mark,y],[x+mark,y]],vec![[x,y-mark],[x,y+mark]]]
        {
            outlines.push(Outline {vertices,width_mm:0.0,color:0x8b4176,entity:None});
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
    fn fit(bounds: Bounds<Pixels>, [min,max]: [Coordinate;2], zoom: f64) -> Self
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
    fn paint(&self, window: &mut Window, projection: &Projection, color: u32)
    {
        let width = px((self.width_mm*projection.scale).clamp(1.4,240.0) as f32);
        stroke(window,self.vertices.iter().map(|point| projection.apply(*point)),width,rgb(color).into());
    }
}

fn array(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}
