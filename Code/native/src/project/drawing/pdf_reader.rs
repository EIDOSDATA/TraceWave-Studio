//! @brief 별도 PDF 파서에서 실제 쪽, 한글 문자열과 벡터를 읽어 고정 배치와 비교한다.

use super::{Point, edges, pdf, rows};
use crate::project::sha256;
use crate::{Error, Result};
use lopdf::{Dictionary, Document, Object, content::Operation};
use serde_json::{Value,json};
use ttf_parser::{Face,GlyphId};

const EPSILON: f64 = 1e-4;
const MISMATCH: Error = Error::Integrity("PDF의 실제 용지, 글리프 또는 도면 벡터가 고정한 검토와 다릅니다.");

pub(super) fn read_pages(raw: &[u8], pages: &[Value], font: &Value) -> Result<Value>
{
    let document = checked(Document::load_mem(raw))?;
    let found = document.get_pages();
    need(found.len() == pages.len() && !document.is_encrypted())?;
    let mut count = 0;
    let mut error = 0.0_f64;
    let mut embedded_hash = None;
    let mut is_subset = None;
    for (id,page) in found.into_values().zip(pages)
    {
        let dictionary = checked(document.get_dictionary(id))?;
        need(!dictionary.has(b"Annots") && !dictionary.has(b"Rotate") && !dictionary.has(b"UserUnit")
            && !dictionary.has(b"CropBox"))?;
        let [x,y,w,h] = super::svg::box_mm(&page["view_box_mm"])?;
        let bounds = [x,y,x+w,y+h].map(|value| value*pdf::MM_TO_PT);
        close_list(checked(checked(dictionary.get(b"MediaBox"))?.as_array())?,&bounds,EPSILON*pdf::MM_TO_PT)?;
        let resources = checked(checked(dictionary.get(b"Resources"))?.as_dict())?;
        let fonts = checked(checked(resources.get(b"Font"))?.as_dict())?;
        let source = font_dictionary(&document,fonts,pdf::FONT)?;
        need(checked(checked(source.get(b"Subtype"))?.as_name())? == b"Type0"
            && checked(checked(source.get(b"Encoding"))?.as_name())? == b"Identity-H")?;
        let name = checked(checked(source.get(b"BaseFont"))?.as_name())?;
        let original_name = font["postscript_name"].as_str().ok_or(MISMATCH)?.as_bytes();
        let subset = name.len() == original_name.len()+7 && name[6] == b'+' && name[..6].iter().all(u8::is_ascii_uppercase);
        need((subset || name.len() == original_name.len()) && name.ends_with(original_name))?;
        need(is_subset.is_none_or(|original| original == subset))?;
        is_subset = Some(subset);
        let children = checked(checked(source.get(b"DescendantFonts"))?.as_array())?;
        need(children.len() == 1)?;
        let descendant = checked(document.get_dictionary(checked(children[0].as_reference())?))?;
        need(checked(checked(descendant.get(b"Subtype"))?.as_name())? == b"CIDFontType2")?;
        let descriptor = font_dictionary(&document,descendant,b"FontDescriptor")?;
        let embedded = stream(&document,descriptor,b"FontFile2")?;
        let hash = sha256(embedded);
        need(subset || font["sha256"] == hash)?;
        if let Some(original) = &embedded_hash
        {
            need(original == &hash)?;
        }
        embedded_hash = Some(hash);
        let face = Face::parse(embedded,0).map_err(|_| MISMATCH)?;
        let map = stream(&document,descendant,b"CIDToGIDMap")?;
        let widths = checked(checked(descendant.get(b"W"))?.as_array())?;
        need(widths.len() == 2 && checked(widths[0].as_i64())? == 1)?;
        let widths = checked(widths[1].as_array())?;
        need(map.len() == 2*widths.len()+2)?;
        for (width,entry) in widths.iter().zip(map[2..].chunks_exact(2))
        {
            let gid = GlyphId(u16::from_be_bytes([entry[0],entry[1]]));
            let advance = face.glyph_hor_advance(gid).ok_or(MISMATCH)?;
            need(gid.0 != 0 && close(number(width)?,1000.0*f64::from(advance)/f64::from(face.units_per_em()),EPSILON))?;
        }
        let encoding = checked(source.get_font_encoding(&document))?;
        let operations = checked(document.get_and_decode_page_content(id))?.operations;
        let mut cursor = Cursor {remaining:&operations};
        cursor.take("q")?;
        close_list(cursor.take("cm")?,&[1.0,0.0,0.0,1.0,0.0,0.0],EPSILON)?;
        let pt = pdf::MM_TO_PT;
        close_list(cursor.take("cm")?,&[pt,0.0,0.0,pt,0.0,0.0],EPSILON)?;
        for (index,item) in rows(&page["primitives"])?.iter().enumerate()
        {
            let marked = cursor.take("BDC")?;
            need(marked.len() == 2 && checked(marked[0].as_name())? == b"TraceWave"
                && checked(checked(checked(marked[1].as_dict())?.get(b"Id"))?.as_i64())? == index as i64)?;
            cursor.take("q")?;
            if let Some(clip) = item.get("clip_rect_mm")
            {
                close_list(cursor.take("re")?,&super::svg::box_mm(clip)?,EPSILON)?;
                cursor.take("W")?;
                cursor.take("n")?;
            }
            let stroke = !item["stroke"].is_null();
            let fill = !item["fill"].is_null();
            if stroke
            {
                color(cursor.take("RG")?,&item["stroke"])?;
                close_list(cursor.take("w")?,&[edges::number(&item["stroke_width_mm"])?],EPSILON)?;
            }
            if fill
            {
                color(cursor.take("rg")?,&item["fill"])?;
            }
            match item["kind"].as_str()
            {
                Some("text") =>
                {
                    annotation(&mut cursor,item,&encoding,widths)?;
                }
                Some("line") =>
                {
                    close_list(cursor.take("m")?,&edges::point(&item["start"])?,EPSILON)?;
                    close_list(cursor.take("l")?,&edges::point(&item["end"])?,EPSILON)?;
                    cursor.take("S")?;
                }
                Some("path") =>
                {
                    for ring in rows(&item["loops"])?
                    {
                        error = error.max(outline(&mut cursor,rows(ring)?)?);
                        cursor.take("h")?;
                    }
                    cursor.take(match (fill,stroke)
                    {
                        (true,true) => "B*",
                        (true,false) => "f*",
                        (false,true) => "S",
                        (false,false) => return Err(MISMATCH),
                    })?;
                }
                _ => return Err(MISMATCH),
            }
            cursor.take("Q")?;
            cursor.take("EMC")?;
            count += 1;
        }
        cursor.take("Q")?;
        need(cursor.remaining.is_empty())?;
    }
    Ok(json!({"reader":"lopdf 및 별도 좌표·문자 폭 산술","pages":pages.len(),"objects":count,
        "pdf_arc_encoding":"cubic_bezier_maximum_15_deg","coordinate_tolerance_mm":EPSILON,
        "sampled_maximum_radial_error_mm":error,"embedded_font_sha256":embedded_hash,"font_subset":is_subset}))
}

fn font_dictionary<'a>(document: &'a Document, owner: &'a Dictionary, key: &[u8]) -> Result<&'a Dictionary>
{
    checked(document.get_dictionary(checked(checked(owner.get(key))?.as_reference())?))
}

fn stream<'a>(document: &'a Document, owner: &Dictionary, key: &[u8]) -> Result<&'a [u8]>
{
    let entry = checked(checked(document.get_object(checked(checked(owner.get(key))?.as_reference())?))?.as_stream())?;
    need(!entry.dict.has(b"Filter"))?;
    Ok(&entry.content)
}

fn annotation(cursor: &mut Cursor<'_>, item: &Value, encoding: &lopdf::Encoding<'_>, widths: &[Object]) -> Result<()>
{
    cursor.take("BT")?;
    let font = cursor.take("Tf")?;
    let size = edges::number(&item["height_mm"])?;
    need(font.len() == 2 && checked(font[0].as_name())? == pdf::FONT && close(number(&font[1])?,size,EPSILON))?;
    let matrix = cursor.take("Tm")?;
    need(matrix.len() == 6)?;
    close_list(&matrix[..4],&[1.0,0.0,0.0,1.0],EPSILON)?;
    let body = cursor.take("Tj")?;
    need(body.len() == 1)?;
    let raw = checked(body[0].as_str())?;
    need(raw.len()%2 == 0 && checked(Document::decode_text(encoding,raw))? == item["text"].as_str().ok_or(MISMATCH)?)?;
    let mut width = 0.0;
    for code in raw.chunks_exact(2)
    {
        let cid = u16::from_be_bytes([code[0],code[1]]).checked_sub(1).ok_or(MISMATCH)?;
        width += number(widths.get(usize::from(cid)).ok_or(MISMATCH)?)?;
    }
    let factor = match item["align"].as_str()
    {
        Some("left") => 0.0,
        Some("center") => 0.5,
        Some("right") => 1.0,
        _ => return Err(MISMATCH),
    };
    let [x,y] = edges::point(&item["position"])?;
    need(close(number(&matrix[4])?+factor*size*width/1000.0,x,EPSILON) && close(number(&matrix[5])?,y,EPSILON))?;
    cursor.take("ET")?;
    Ok(())
}

fn outline(cursor: &mut Cursor<'_>, ring: &[Value]) -> Result<f64>
{
    let first = ring.first().ok_or(MISMATCH)?;
    let start = if first["kind"] == "line" {edges::point(&first["start"])?}
        else {polar(first,edges::number(&first["start_deg"])?)?};
    close_list(cursor.take("m")?,&start,EPSILON)?;
    let mut current = start;
    let mut max_error = 0.0_f64;
    for item in ring
    {
        if item["kind"] == "line"
        {
            let end = edges::point(&item["end"])?;
            close_list(cursor.take("l")?,&end,EPSILON)?;
            current = end;
        }
        else
        {
            let start = edges::number(&item["start_deg"])?;
            let sweep = edges::number(&item["sweep_deg"])?;
            let radius = edges::number(&item["radius"])?;
            let center = edges::point(&item["center"])?;
            let count = (sweep.abs()/15.0).ceil() as usize;
            for index in 1..=count
            {
                let tuple = cursor.take("c")?;
                need(tuple.len() == 6)?;
                let x = number(&tuple[4])?;
                let y = number(&tuple[5])?;
                close_list(&tuple[4..],&polar(item,start+sweep*index as f64/count as f64)?,EPSILON)?;
                let controls = [[number(&tuple[0])?,number(&tuple[1])?],[number(&tuple[2])?,number(&tuple[3])?]];
                for t in [0.125_f64,0.25,0.5,0.75,0.875]
                {
                    let u = 1.0-t;
                    let p = [x,y];
                    let point = |axis| u*u*u*current[axis]+3.0*u*u*t*controls[0][axis]
                        +3.0*u*t*t*controls[1][axis]+t*t*t*p[axis];
                    let deviation = ((point(0)-center[0]).hypot(point(1)-center[1])-radius).abs();
                    need(deviation <= EPSILON)?;
                    max_error = max_error.max(deviation);
                }
                current = [x,y];
            }
        }
    }
    Ok(max_error)
}

fn polar(item: &Value, degrees: f64) -> Result<Point>
{
    let [x,y] = edges::point(&item["center"])?;
    let radius = edges::number(&item["radius"])?;
    let (sin,cos) = degrees.to_radians().sin_cos();
    Ok([x+radius*cos,y+radius*sin])
}

fn color(values: &[Object], expected: &Value) -> Result<()>
{
    let rgb = rows(expected)?.iter().map(|channel| edges::number(channel).map(|value| value/255.0)).collect::<Result<Vec<_>>>()?;
    close_list(values,&rgb,EPSILON)
}

struct Cursor<'a>
{
    remaining: &'a [Operation],
}

impl<'a> Cursor<'a>
{
    fn take(&mut self, operator: &str) -> Result<&'a [Object]>
    {
        let (next,remaining) = self.remaining.split_first().ok_or(MISMATCH)?;
        need(next.operator == operator)?;
        self.remaining = remaining;
        Ok(&next.operands)
    }
}

fn number(value: &Object) -> Result<f64>
{
    let value = checked(value.as_float_f64())?;
    need(value.is_finite())?;
    Ok(value)
}

fn close_list(values: &[Object], expected: &[f64], tolerance: f64) -> Result<()>
{
    need(values.len() == expected.len())?;
    for (value,expected) in values.iter().zip(expected)
    {
        need(close(number(value)?,*expected,tolerance))?;
    }
    Ok(())
}

fn close(value: f64, expected: f64, tolerance: f64) -> bool
{
    (value-expected).abs() <= tolerance
}

fn need(value: bool) -> Result<()>
{
    if !value
    {
        return Err(MISMATCH);
    }
    Ok(())
}

fn checked<T>(result: lopdf::Result<T>) -> Result<T>
{
    result.map_err(|_| MISMATCH)
}
