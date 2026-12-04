//! @brief 두 후보 도면을 같은 밀리미터 투영으로 읽기 전용 표시한다.

use gpui::{Bounds, Div, Pixels, Role, Window, canvas, div, point, prelude::*, px, rgb};
use serde_json::Value;

use super::super::super::{array, status};
use crate::workspace::stroke;

type Coordinate = [f64;2];

struct Outline
{
    vertices: Vec<Coordinate>,
    width_mm: f64,
    color: u32,
}

struct Drawing
{
    outlines: Vec<Outline>,
    board: bool,
    shape_count: usize,
    omissions: Vec<String>,
}

pub(super) fn drawing(before: &Value, after: &Value, show_before: bool) -> Div
{
    let before = Drawing::from_scene(before);
    let after = Drawing::from_scene(after);
    let limits = limits(before.outlines.iter().chain(&after.outlines));
    let selected = if show_before {before} else {after};
    let heading = if show_before {"기준 도형"} else {"후보 도형"};
    let description = format!("{heading} · 도형 {}개 · 단위 mm",selected.shape_count);
    let mut pane = div().w_full().flex().flex_col().gap_2()
        .child(div().id("sweep-adoption-scene").accessibility_id("sweep-adoption-scene")
            .role(Role::Image).aria_label(description).w_full().h(px(232.)).overflow_hidden()
            .border_1().border_color(rgb(0xd0d8e3)).bg(rgb(0xffffff))
            .child(canvas(|_,_,_| {},move |bounds,_,window,_| paint(window,bounds,&selected.outlines,limits)).size_full()));
    if !selected.board
    {
        pane = pane.child(status("sweep-adoption-board-missing","기판 외곽 미기록".to_owned()));
    }
    for (index,message) in selected.omissions.into_iter().enumerate()
    {
        pane = pane.child(status(format!("sweep-adoption-scene-omission-{index}"),message));
    }
    pane
}

impl Drawing
{
    fn from_scene(scene: &Value) -> Self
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
        outlines.extend(border.map(|vertices| Outline {vertices,width_mm:0.0,color:0x517491}));
        let mut shape_count = 0;
        for row in array(&scene["shapes"])
        {
            if append_shape(row,&mut outlines).is_some()
            {
                shape_count += 1;
            }
            else
            {
                let label = row["label"].as_str().unwrap_or("도형");
                omissions.push(format!("{label}의 투영 좌표가 유효하지 않습니다."));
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
        Self {outlines,board,shape_count,omissions}
    }
}

fn append_shape(row: &Value, outlines: &mut Vec<Outline>) -> Option<()>
{
    let color = match row["role"].as_str()
    {
        Some("ground") => 0x68849f,
        Some("feed") => 0xa45621,
        _ => 0x1264a8,
    };
    let mut add = |vertices,width_mm| outlines.push(Outline {vertices,width_mm,color});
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
                let (sin,cos) = scalar(&row["rotation"])?.to_radians().sin_cos();
                let half = [width/2.0,height/2.0];
                let vertices = [[-half[0],-half[1]],[half[0],-half[1]],[half[0],half[1]],[-half[0],half[1]],[-half[0],-half[1]]]
                    .into_iter().map(|[x,y]| [center[0]+x*cos-y*sin,center[1]+x*sin+y*cos]).collect();
                add(vertices,0.0);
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

fn append_port(row: &Value, outlines: &mut Vec<Outline>)
{
    if let Some([x,y]) = xy(&row["point_mm"])
    {
        let mark = 0.22;
        for vertices in [vec![[x-mark,y],[x+mark,y]],vec![[x,y-mark],[x,y+mark]]]
        {
            outlines.push(Outline {vertices,width_mm:0.0,color:0x8b4176});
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

fn paint(window: &mut Window, bounds: Bounds<Pixels>, outlines: &[Outline], [min,max]: [Coordinate;2])
{
    let at = bounds.center();
    let center = [(min[0]+max[0])/2.0,(min[1]+max[1])/2.0];
    let width = f64::from((bounds.size.width-px(32.0)).max(px(1.0)));
    let height = f64::from((bounds.size.height-px(32.0)).max(px(1.0)));
    let scale = (width/(max[0]-min[0]).max(1.0)).min(height/(max[1]-min[1]).max(1.0));
    for outline in outlines
    {
        let width = px((outline.width_mm*scale).clamp(1.4,140.0) as f32);
        let points = outline.vertices.iter().map(|&[x,y]| {
            point(at.x+px(((x-center[0])*scale) as f32),at.y-px(((y-center[1])*scale) as f32))
        });
        stroke(window,points,width,rgb(outline.color).into());
    }
}
