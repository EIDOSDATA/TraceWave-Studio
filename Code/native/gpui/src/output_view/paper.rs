//! @brief 공용 코어의 종이 좌표와 벡터만 GPUI에서 표시한다.

use gpui::{App, Bounds, ContentMask, Div, Hsla, PathBuilder, Pixels, Point, Role, SharedString, TextAlign, TextRun, Window,
    canvas, div, fill, point, prelude::*, px, rgb, size};
use serde_json::Value;
use std::rc::Rc;

use super::rows;

type Coordinate = [f64; 2];

/// @brief 원래 종이 영역을 같은 가로·세로 배율로 창 좌표에 맞춘다.
struct Paper
{
    origin: Point<Pixels>,
    view: [f64; 4],
    scale: f64,
}

impl Paper
{
    fn fit(bounds: Bounds<Pixels>, page: &Value) -> Option<Self>
    {
        let view = &page["view_box_mm"];
        let view = [view[0].as_f64()?,view[1].as_f64()?,view[2].as_f64()?,view[3].as_f64()?];
        if view[2] <= 0.0 || view[3] <= 0.0
        {
            return None;
        }
        let width = f64::from(bounds.size.width - px(24.)).max(1.0);
        let height = f64::from(bounds.size.height - px(24.)).max(1.0);
        let scale = (width/view[2]).min(height/view[3]);
        let origin = bounds.origin + point((bounds.size.width-px((scale*view[2]) as f32))/2.,
            (bounds.size.height-px((scale*view[3]) as f32))/2.);
        Some(Self {origin,view,scale})
    }

    fn length(&self, millimeters: f64) -> Pixels
    {
        px((millimeters*self.scale) as f32)
    }

    fn position(&self, [x,y]: Coordinate) -> Point<Pixels>
    {
        self.origin + point(self.length(x-self.view[0]),self.length(self.view[1]+self.view[3]-y))
    }

    fn paint(&self, page: &Value, window: &mut Window, cx: &mut App)
    {
        let bounds = Bounds::new(self.origin,size(self.length(self.view[2]),self.length(self.view[3])));
        window.paint_quad(fill(bounds,rgb(0xffffff)));
        for item in rows(&page["primitives"])
        {
            if let Some(rectangle) = item.get("clip_rect_mm")
            {
                let values = [rectangle[0].as_f64(),rectangle[1].as_f64(),rectangle[2].as_f64(),rectangle[3].as_f64()];
                if let [Some(x),Some(y),Some(width),Some(height)] = values
                    && width > 0.0 && height > 0.0
                {
                    let bounds = Bounds::new(self.position([x,y+height]),size(self.length(width),self.length(height)));
                    window.with_content_mask(Some(ContentMask {bounds}),|window| self.paint_item(item,window,cx));
                }
            }
            else
            {
                self.paint_item(item,window,cx);
            }
        }
    }

    fn paint_item(&self, item: &Value, window: &mut Window, cx: &mut App)
    {
        match item["kind"].as_str()
        {
            Some("line") =>
            {
                if let Some((start,end)) = coordinate(&item["start"]).zip(coordinate(&item["end"]))
                    && let Some((color,width)) = paint_color(&item["stroke"]).zip(item["stroke_width_mm"].as_f64())
                {
                    let mut path = PathBuilder::stroke(self.length(width));
                    path.move_to(self.position(start));
                    path.line_to(self.position(end));
                    if let Ok(path) = path.build()
                    {
                        window.paint_path(path,color);
                    }
                }
            }
            Some("path") =>
            {
                if let Some(color) = paint_color(&item["fill"])
                {
                    self.paint_loops(item, PathBuilder::fill(),color,window);
                }
                if let Some((color,width)) = paint_color(&item["stroke"]).zip(item["stroke_width_mm"].as_f64())
                {
                    self.paint_loops(item,PathBuilder::stroke(self.length(width)),color,window);
                }
            }
            Some("text") => self.paint_text(item,window,cx),
            _ => (),
        }
    }

    fn paint_loops(&self, item: &Value, mut path: PathBuilder, color: Hsla, window: &mut Window)
    {
        for contour in rows(&item["loops"])
        {
            if self.append_loop(&mut path,rows(contour)).is_none()
            {
                return;
            }
        }
        if let Ok(path) = path.build()
        {
            window.paint_path(path,color);
        }
    }

    fn append_loop(&self, path: &mut PathBuilder, edges: &[Value]) -> Option<()>
    {
        for (index,edge) in edges.iter().enumerate()
        {
            match edge["kind"].as_str()?
            {
                "line" =>
                {
                    if index == 0
                    {
                        path.move_to(self.position(coordinate(&edge["start"])?));
                    }
                    path.line_to(self.position(coordinate(&edge["end"])?));
                }
                "arc" =>
                {
                    let [x,y] = coordinate(&edge["center"])?;
                    let radius = edge["radius"].as_f64()?;
                    let start = edge["start_deg"].as_f64()?;
                    let sweep = edge["sweep_deg"].as_f64()?;
                    let position = |turn: f64| {
                        let (sin,cos) = turn.to_radians().sin_cos();
                        self.position([x+radius*cos,y+radius*sin])
                    };
                    if index == 0
                    {
                        path.move_to(position(start));
                    }
                    let span = self.length(radius);
                    let segments = (sweep.abs()/90.0).ceil() as usize;
                    for segment in 1..=segments
                    {
                        let end = position(start+sweep*segment as f64/segments as f64);
                        path.arc_to(point(span,span),px(0.),false,sweep < 0.0,end);
                    }
                }
                _ => return None,
            }
        }
        path.close();
        Some(())
    }

    fn paint_text(&self, item: &Value, window: &mut Window, cx: &mut App)
    {
        let (Some(text),Some(at),Some(height),Some(color)) = (item["text"].as_str(),coordinate(&item["position"]),
            item["height_mm"].as_f64(),paint_color(&item["fill"])) else
        {
            return;
        };
        let size = self.length(height);
        let font = window.text_style().font();
        let run = TextRun {len:text.len(),font,color,background_color:None,underline:None,strikethrough:None};
        let line = window.text_system().shape_line(SharedString::from(text.to_owned()),size,&[run],None);
        let alignment = match item["align"].as_str()
        {
            Some("center") => line.width()/2.,
            Some("right") => line.width(),
            _ => px(0.),
        };
        let origin = self.position(at)-point(alignment,line.ascent);
        let _ = line.paint(origin,line.ascent+line.descent,TextAlign::Left,None,window,cx);
    }
}

pub(super) fn preview(page: Rc<Value>, description: String) -> Div
{
    preview_panel(page,description,"output-paper",450.)
}

/// @brief 좁은 제조 검토와 종이에 동일한 벡터 표시를 사용한다.
pub(super) fn preview_panel(page: Rc<Value>, description: String, id: &'static str, height: f32) -> Div
{
    div().child(div().id(id).accessibility_id(id).role(Role::Image).aria_label(description)
        .w_full().h(px(height)).overflow_hidden().border_1().border_color(rgb(0x9aafbf)).bg(rgb(0xe3eaf1))
        .child(canvas(|_,_,_| (),move |bounds,_,window,cx| {
            if let Some(paper) = Paper::fit(bounds,&page)
            {
                paper.paint(&page,window,cx);
            }
        }).size_full()))
}

fn coordinate(value: &Value) -> Option<Coordinate>
{
    Some([value[0].as_f64()?,value[1].as_f64()?])
}

fn paint_color(value: &Value) -> Option<Hsla>
{
    let red = value[0].as_u64()? as u32;
    let green = value[1].as_u64()? as u32;
    let blue = value[2].as_u64()? as u32;
    Some(rgb((red << 16) | (green << 8) | blue).into())
}
