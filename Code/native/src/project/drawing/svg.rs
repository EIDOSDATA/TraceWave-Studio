//! @brief 공통 기술 도면 벡터를 UTF-8과 실제 밀리미터의 SVG로 기록한다.

use super::{edges, rows, Point};
use crate::{Error, Result};
use serde_json::Value;
use std::fmt::Write;

pub(super) const NAMESPACE: &str = "http://www.w3.org/2000/svg";

pub(super) fn write_page(page: &Value) -> Result<Vec<u8>>
{
    let view = box_mm(&page["view_box_mm"])?;
    let [x,y,width,height] = view;
    let mut output = String::new();
    write!(output,"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"{NAMESPACE}\" version=\"1.1\" width=\"{width}mm\" height=\"{height}mm\" viewBox=\"{x} {} {width} {height}\">\n",-y-height)
        .expect("SVG 문자열 쓰기");
    let primitives = rows(&page["primitives"])?;
    if primitives.iter().any(|item| item.get("clip_rect_mm").is_some())
    {
        output.push_str("<defs>\n");
        for (index,rectangle) in primitives.iter().enumerate().filter_map(|(index,item)| Some((index,item.get("clip_rect_mm")?)))
        {
            let [x,y,w,h] = box_mm(rectangle)?;
            writeln!(output,"<clipPath id=\"clip{index}\" clipPathUnits=\"userSpaceOnUse\"><rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\"/></clipPath>")
                .expect("SVG 상세 영역 쓰기");
        }
        output.push_str("</defs>\n");
    }
    else
    {
        output.push_str("<defs/>\n");
    }
    for (index,item) in primitives.iter().enumerate()
    {
        let kind = item["kind"].as_str().ok_or(Error::Integrity("SVG 벡터 종류가 없습니다."))?;
        if !matches!(kind,"path" | "line" | "text")
        {
            return Err(Error::Unsupported("SVG에서 지원하지 않는 도면 벡터입니다."));
        }
        output.push_str("<g transform=\"scale(1,-1)\"");
        if item.get("clip_rect_mm").is_some()
        {
            write!(output," clip-path=\"url(#clip{index})\"").expect("SVG 상세 영역 참조 쓰기");
        }
        write!(output,"><{kind} id=\"p{index}\"").expect("SVG 문자열 쓰기");
        for (attribute,field) in [("data-source-id","source_id"),("data-layer-id","layer_id"),("data-net-id","net_id"),("data-role","role")]
        {
            let value = escaped(item[field].as_str().unwrap_or_default())?;
            write!(output," {attribute}=\"{value}\"").expect("SVG 문자열 쓰기");
        }
        let fill = color(&item["fill"])?;
        let stroke = color(&item["stroke"])?;
        let width = edges::number(&item["stroke_width_mm"])?;
        write!(output," fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{width}\"").expect("SVG 문자열 쓰기");
        match kind
        {
            "path" =>
            {
                let path = path(item)?;
                write!(output," d=\"{path}\" fill-rule=\"evenodd\"/>").expect("SVG 문자열 쓰기");
            }
            "line" =>
            {
                let [x1,y1] = edges::point(&item["start"])?;
                let [x2,y2] = edges::point(&item["end"])?;
                write!(output," x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\"/>").expect("SVG 문자열 쓰기");
            }
            "text" =>
            {
                let [x,y] = edges::point(&item["position"])?;
                let height = edges::number(&item["height_mm"])?;
                let anchor = match item["align"].as_str()
                {
                    Some("left") => "start",
                    Some("right") => "end",
                    Some("center") => "middle",
                    _ => return Err(Error::Integrity("SVG 주석의 정렬이 유효하지 않습니다.")),
                };
                let text = escaped(item["text"].as_str().ok_or(Error::Integrity("SVG 주석 원문이 없습니다."))?)?;
                write!(output," x=\"{x}\" y=\"{}\" transform=\"scale(1,-1)\" font-family=\"Malgun Gothic, sans-serif\" font-size=\"{height}\" text-anchor=\"{anchor}\">{text}</text>",-y)
                    .expect("SVG 문자열 쓰기");
            }
            _ => unreachable!("확인한 SVG 벡터 종류가 필요합니다."),
        }
        output.push_str("</g>\n");
    }
    output.push_str("</svg>\n");
    Ok(output.into_bytes())
}

fn path(primitive: &Value) -> Result<String>
{
    let mut path = String::new();
    for edges in rows(&primitive["loops"])?
    {
        let edges = rows(edges)?;
        let first = edges.first().ok_or(Error::Geometry("SVG 외곽은 비어 있을 수 없습니다."))?;
        let start = if first["kind"] == "line" {edges::point(&first["start"])?} else
        {
            polar(edges::point(&first["center"])?,edges::number(&first["radius"])?,edges::number(&first["start_deg"])?)
        };
        write!(path,"M {} {} ",start[0],start[1]).expect("SVG 경로 문자열 쓰기");
        for edge in edges
        {
            match edge["kind"].as_str()
            {
                Some("line") =>
                {
                    let [x,y] = edges::point(&edge["end"])?;
                    write!(path,"L {x} {y} ").expect("SVG 경로 문자열 쓰기");
                }
                Some("arc") =>
                {
                    let center = edges::point(&edge["center"])?;
                    let radius = edges::number(&edge["radius"])?;
                    let start = edges::number(&edge["start_deg"])?;
                    let sweep = edges::number(&edge["sweep_deg"])?;
                    if radius <= 0.0 || sweep == 0.0 || sweep.abs() > 360.0
                    {
                        return Err(Error::Geometry("SVG의 원호 반지름 또는 방향이 장식 벡터와 다릅니다."));
                    }
                    let parts = (sweep.abs()/180.0).ceil() as usize;
                    let flag = u8::from(sweep > 0.0);
                    for index in 1..=parts
                    {
                        let [x,y] = polar(center,radius,start+sweep*index as f64/parts as f64);
                        write!(path,"A {radius} {radius} 0 0 {flag} {x} {y} ").expect("SVG 경로 문자열 쓰기");
                    }
                }
                _ => return Err(Error::Integrity("SVG 경계에 선 또는 원호가 필요합니다.")),
            }
        }
        path.push_str("Z ");
    }
    path.pop();
    Ok(path)
}

fn polar([x,y]: Point, radius: f64, angle: f64) -> Point
{
    let (sin,cos) = angle.to_radians().sin_cos();
    [x+radius*cos,y+radius*sin]
}

pub(super) fn box_mm(value: &Value) -> Result<[f64;4]>
{
    if !value.as_array().is_some_and(|items| items.len() == 4)
    {
        return Err(Error::Integrity("SVG 용지의 원래 위치와 크기 네 값이 필요합니다."));
    }
    Ok([edges::number(&value[0])?,edges::number(&value[1])?,edges::number(&value[2])?,edges::number(&value[3])?])
}

fn color(value: &Value) -> Result<String>
{
    if value.is_null()
    {
        return Ok("none".to_owned());
    }
    let channels = rows(value)?;
    if channels.len() != 3
    {
        return Err(Error::Integrity("도면의 칠에는 RGB 채널 세 개가 필요합니다."));
    }
    let byte = |number: &Value| number.as_u64().and_then(|number| u8::try_from(number).ok())
        .ok_or(Error::Integrity("도면 RGB 채널의 정수 범위가 다릅니다."));
    Ok(format!("#{:02x}{:02x}{:02x}",byte(&channels[0])?,byte(&channels[1])?,byte(&channels[2])?))
}

fn escaped(value: &str) -> Result<String>
{
    let mut output = String::with_capacity(value.len());
    for ch in value.chars()
    {
        match ch
        {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&apos;"),
            '\t' => output.push_str("&#9;"),
            '\r' => output.push_str("&#13;"),
            '\n' => output.push_str("&#10;"),
            '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}' => output.push(ch),
            _ => return Err(Error::Unsupported("SVG에 기록할 수 없는 XML 제어 문자가 원문에 있습니다.")),
        }
    }
    Ok(output)
}
