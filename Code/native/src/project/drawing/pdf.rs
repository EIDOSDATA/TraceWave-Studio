//! @brief 저장한 종이 벡터와 실제 한글 글리프를 여러 쪽의 기술 도면 PDF로 기록한다.

use super::{Point, edges, pdf_font, rows};
use crate::{Error, Result};
use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str, TextStr,
    types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap}};
use serde_json::Value;

pub(super) const MM_TO_PT: f64 = 72.0/25.4;
pub(super) const FONT: &[u8] = b"TWFont";
const TAG: Name<'static> = Name(b"TraceWave");

/// @brief 여러 기술 도면 쪽이 한 PDF와 공용 임베딩 글꼴을 사용한다.
pub(super) fn write_pages(pages: &[Value], embedded: &pdf_font::Embedded) -> Result<Vec<u8>>
{
    let catalog = Ref::new(1);
    let tree = Ref::new(2);
    let font = Ref::new(3);
    let info = Ref::new(9);
    let mut document = Pdf::new();
    document.catalog(catalog).pages(tree);
    document.document_info(info).producer(TextStr("TraceWave Studio / native PDF"));
    let page_ids = (0..pages.len()).map(|index| Ref::new(10+2*index as i32)).collect::<Vec<_>>();
    document.pages(tree).kids(page_ids.iter().copied()).count(pages.len() as i32);
    write_font(&mut document,font,embedded)?;
    for (page,page_id) in pages.iter().zip(page_ids)
    {
        let content_id = Ref::new(page_id.get()+1);
        let [x,y,w,h] = super::svg::box_mm(&page["view_box_mm"])?;
        let bounds = [x,y,x+w,y+h].map(|mm| (mm*MM_TO_PT) as f32);
        let mut node = document.page(page_id);
        node.parent(tree).media_box(Rect::new(bounds[0],bounds[1],bounds[2],bounds[3])).contents(content_id);
        node.resources().fonts().pair(Name(FONT),font);
        node.finish();
        document.stream(content_id,&paint(page,embedded)?);
    }
    Ok(document.finish())
}

fn write_font(document: &mut Pdf, root: Ref, embedded: &pdf_font::Embedded) -> Result<()>
{
    let cid = Ref::new(4);
    let descriptor = Ref::new(5);
    let source = Ref::new(6);
    let unicode = Ref::new(7);
    let cid_map = Ref::new(8);
    let system = SystemInfo {registry:Str(b"Adobe"),ordering:Str(b"Identity"),supplement:0};
    let name = Name(embedded.name.as_bytes());
    document.type0_font(root).base_font(name).encoding_predefined(Name(b"Identity-H")).descendant_font(cid).to_unicode(unicode);
    let mut descendant = document.cid_font(cid);
    descendant.subtype(CidFontType::Type2).base_font(name).system_info(system).font_descriptor(descriptor)
        .default_width(1000.0).cid_to_gid_map_stream(cid_map);
    let mut used = embedded.glyphs.iter().collect::<Vec<_>>();
    used.sort_by_key(|(_,glyph)| glyph.cid);
    descendant.widths().consecutive(1,used.iter().map(|(_,glyph)| glyph.width));
    descendant.finish();
    let [left,bottom,right,top] = embedded.bbox;
    let mut flags = FontFlags::SYMBOLIC;
    if embedded.italic_angle != 0.0
    {
        flags |= FontFlags::ITALIC;
    }
    document.font_descriptor(descriptor).name(name).flags(flags).bbox(Rect::new(left,bottom,right,top))
        .italic_angle(embedded.italic_angle).ascent(embedded.ascent).descent(embedded.descent)
        .cap_height(embedded.cap_height).stem_v(80.0).font_file2(source);
    let len = i32::try_from(embedded.raw.len()).map_err(|_| Error::Resource("PDF 임베딩 글꼴 크기 상한을 초과했습니다."))?;
    document.stream(source,&embedded.raw).pair(Name(b"Length1"),len);
    let mut cmap = UnicodeCmap::new(Name(b"TraceWaveUnicode"),system);
    let mut map = vec![0,0];
    for (raw,glyph) in used
    {
        cmap.pair_with_multiple(glyph.cid,raw.chars());
        map.extend_from_slice(&glyph.gid.to_be_bytes());
    }
    document.stream(unicode,&cmap.finish().into_vec());
    document.stream(cid_map,&map);
    Ok(())
}

fn paint(page: &Value, font: &pdf_font::Embedded) -> Result<Vec<u8>>
{
    let mut content = Content::new();
    let pt = MM_TO_PT as f32;
    content.save_state().transform([1.0,0.0,0.0,1.0,0.0,0.0]).transform([pt,0.0,0.0,pt,0.0,0.0]);
    for (index,item) in rows(&page["primitives"])?.iter().enumerate()
    {
        let mut marked = content.begin_marked_content_with_properties(TAG);
        marked.properties().pair(Name(b"Id"),index as i32);
        marked.finish();
        content.save_state();
        if let Some(rectangle) = item.get("clip_rect_mm")
        {
            let [x,y,w,h] = super::svg::box_mm(rectangle)?;
            content.rect(x as f32,y as f32,w as f32,h as f32).clip_nonzero().end_path();
        }
        let stroke = color(&item["stroke"])?;
        let fill = color(&item["fill"])?;
        if let Some([r,g,b]) = stroke
        {
            content.set_stroke_rgb(r,g,b).set_line_width(edges::number(&item["stroke_width_mm"])? as f32);
        }
        if let Some([r,g,b]) = fill
        {
            content.set_fill_rgb(r,g,b);
        }
        match item["kind"].as_str()
        {
            Some("text") => annotation(&mut content,item,font)?,
            Some("line") =>
            {
                let [x,y] = edges::point(&item["start"])?;
                let [u,v] = edges::point(&item["end"])?;
                content.move_to(x as f32,y as f32).line_to(u as f32,v as f32).stroke();
            }
            Some("path") =>
            {
                for ring in rows(&item["loops"])?
                {
                    draw_edges(&mut content,rows(ring)?)?;
                    content.close_path();
                }
                match (fill.is_some(),stroke.is_some())
                {
                    (true,true) => content.fill_even_odd_and_stroke(),
                    (true,false) => content.fill_even_odd(),
                    (false,true) => content.stroke(),
                    (false,false) => return Err(Error::Integrity("PDF 경계의 채움 또는 선이 필요합니다.")),
                };
            }
            _ => return Err(Error::Unsupported("PDF로 표시할 수 없는 도면 항목입니다.")),
        }
        content.restore_state().end_marked_content();
    }
    content.restore_state();
    Ok(content.finish().into_vec())
}

fn annotation(content: &mut Content, item: &Value, font: &pdf_font::Embedded) -> Result<()>
{
    let text = item["text"].as_str().ok_or(Error::Integrity("PDF 주석 원문이 없습니다."))?;
    let (codes,width) = font.encode(text)?;
    let size = edges::number(&item["height_mm"])?;
    let [x,y] = edges::point(&item["position"])?;
    if item["rotation_deg"] != 0
    {
        return Err(Error::Unsupported("PDF 주석의 회전은 현재 지원하지 않습니다."));
    }
    let factor = match item["align"].as_str()
    {
        Some("left") => 0.0,
        Some("center") => 0.5,
        Some("right") => 1.0,
        _ => return Err(Error::Integrity("PDF 주석의 정렬이 유효하지 않습니다.")),
    };
    let left = x-factor*width*size/1000.0;
    content.begin_text().set_font(Name(FONT),size as f32).set_text_matrix([1.0,0.0,0.0,1.0,left as f32,y as f32])
        .show(Str(&codes)).end_text();
    Ok(())
}

fn draw_edges(content: &mut Content, ring: &[Value]) -> Result<()>
{
    for (index,edge) in ring.iter().enumerate()
    {
        match edge["kind"].as_str()
        {
            Some("line") =>
            {
                if index == 0
                {
                    let [x,y] = edges::point(&edge["start"])?;
                    content.move_to(x as f32,y as f32);
                }
                let [x,y] = edges::point(&edge["end"])?;
                content.line_to(x as f32,y as f32);
            }
            Some("arc") =>
            {
                let center = edges::point(&edge["center"])?;
                let radius = edges::number(&edge["radius"])?;
                let start = edges::number(&edge["start_deg"])?;
                let sweep = edges::number(&edge["sweep_deg"])?;
                if radius <= 0.0 || sweep == 0.0 || sweep.abs() > 360.0
                {
                    return Err(Error::Geometry("PDF 근사에 사용할 원호 반지름과 방향이 유효하지 않습니다."));
                }
                if index == 0
                {
                    let ([x,y],_) = circle(center,radius,start.to_radians());
                    content.move_to(x as f32,y as f32);
                }
                let count = (sweep.abs()/15.0).ceil() as usize;
                let angle = (sweep/count as f64).to_radians();
                let magnitude = 4.0/3.0*(angle/4.0).tan();
                for part in 0..count
                {
                    let theta = start.to_radians()+part as f64*angle;
                    let ([x,y],[a,b]) = circle(center,radius,theta);
                    let ([u,v],[c,d]) = circle(center,radius,theta+angle);
                    content.cubic_to((x+magnitude*a) as f32,(y+magnitude*b) as f32,
                        (u-magnitude*c) as f32,(v-magnitude*d) as f32,u as f32,v as f32);
                }
            }
            _ => return Err(Error::Integrity("PDF 경계에 선 또는 원호가 필요합니다.")),
        }
    }
    Ok(())
}

fn circle([x,y]: Point, radius: f64, radians: f64) -> (Point,Point)
{
    let (sin,cos) = radians.sin_cos();
    ([x+radius*cos,y+radius*sin],[-radius*sin,radius*cos])
}

fn color(value: &Value) -> Result<Option<[f32;3]>>
{
    if value.is_null()
    {
        return Ok(None);
    }
    let mut result = [0.0;3];
    let components = rows(value)?;
    if components.len() != result.len()
    {
        return Err(Error::Integrity("PDF 도면의 RGB 채널은 세 개여야 합니다."));
    }
    for (component,slot) in components.iter().zip(&mut result)
    {
        let value = component.as_u64().and_then(|value| u8::try_from(value).ok())
            .ok_or(Error::Integrity("PDF RGB 채널이 색 범위를 벗어났습니다."))?;
        *slot = f32::from(value)/255.0;
    }
    Ok(Some(result))
}
