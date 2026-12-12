//! @brief SVG 파일을 별도 XML 읽기 경로에서 열고 봉인한 도면과 대조한다.

use super::{edges, rows, svg::NAMESPACE, Point};
use crate::{Error, Result};
use roxmltree::{Document,Node};
use serde_json::{Value,json};

const EPSILON: f64 = 1e-6;
const MISMATCH: Error = Error::Integrity("저장한 SVG의 좌표, 모양 또는 원본 연결이 종이 도면과 다릅니다.");

/// @brief 원본의 종이 크기와 도형을 대조하고 문서 전체의 표시를 바꾸는 속성과 처리 명령을 거부한다.
pub(super) fn read_page(raw: &[u8], page: &Value) -> Result<Value>
{
    let text = std::str::from_utf8(raw).map_err(|_| Error::Integrity("기술 도면 SVG는 UTF-8이어야 합니다."))?;
    let parsed = Document::parse(text).map_err(|_| Error::Integrity("발행한 SVG를 독립 XML 읽기로 열 수 없습니다."))?;
    let root = parsed.root_element();
    require(root.has_tag_name((NAMESPACE, "svg")) && root.attribute("version") == Some("1.1")
        && root.attributes().len() == 4 && parsed.descendants().all(|node| !node.is_pi()))?;
    let [x,y,w,h] = super::svg::box_mm(&page["view_box_mm"])?;
    for (field,value) in [("width",w),("height",h)]
    {
        let millimeters = root.attribute(field).and_then(|input| input.strip_suffix("mm")).ok_or(MISMATCH)?;
        require(close(parse(millimeters)?,value))?;
    }
    let parsed_view = root.attribute("viewBox").ok_or(MISMATCH)?.split_whitespace().map(parse).collect::<Result<Vec<_>>>()?;
    require(parsed_view.len() == 4 && parsed_view.iter().zip([x,-y-h,w,h]).all(|(&actual,expected)| close(actual,expected)))?;
    let mut groups = root.children().filter(Node::is_element);
    let definitions = groups.next().ok_or(MISMATCH)?;
    require(definitions.has_tag_name((NAMESPACE,"defs")) && definitions.attributes().len() == 0)?;
    let mut clips = definitions.children().filter(Node::is_element);
    let primitives = rows(&page["primitives"])?;
    for (index,expected) in primitives.iter().enumerate()
    {
        let group = groups.next().ok_or(MISMATCH)?;
        require(group.has_tag_name((NAMESPACE,"g")) && group.attribute("transform") == Some("scale(1,-1)"))?;
        if let Some(rectangle) = expected.get("clip_rect_mm")
        {
            let identity = format!("clip{index}");
            require(group.attributes().len() == 2 && group.attribute("clip-path") == Some(format!("url(#{identity})").as_str()))?;
            check_clip(clips.next().ok_or(MISMATCH)?,&identity,rectangle)?;
        }
        else
        {
            require(group.attributes().len() == 1)?;
        }
        let mut children = group.children().filter(Node::is_element);
        let element = children.next().ok_or(MISMATCH)?;
        require(children.next().is_none() && element.children().all(|node| !node.is_element()))?;
        check_element(element,expected,index)?;
    }
    require(groups.next().is_none() && clips.next().is_none())?;
    Ok(json!({"reader":"Rust XML parser 및 별도 SVG M/L/A/Z 검증","objects":primitives.len(),"coordinate_tolerance_mm":EPSILON}))
}

/// @brief 실제 XML 자르기 정의와 참조가 봉인한 종이 좌표와 같은지 확인한다.
fn check_clip(node: Node<'_,'_>, identity: &str, expected: &Value) -> Result<()>
{
    require(node.has_tag_name((NAMESPACE,"clipPath")) && node.attribute("id") == Some(identity)
        && node.attribute("clipPathUnits") == Some("userSpaceOnUse") && node.attributes().len() == 2)?;
    let mut children = node.children().filter(Node::is_element);
    let rectangle = children.next().ok_or(MISMATCH)?;
    require(rectangle.has_tag_name((NAMESPACE,"rect")) && rectangle.attributes().len() == 4
        && rectangle.children().all(|node| !node.is_element()) && children.next().is_none())?;
    for (field,value) in ["x","y","width","height"].into_iter().zip(super::svg::box_mm(expected)?)
    {
        require(close(number(rectangle,field)?,value))?;
    }
    Ok(())
}

fn check_element(node: Node<'_,'_>, expected: &Value, index: usize) -> Result<()>
{
    require(node.attribute("id") == Some(format!("p{index}").as_str()))?;
    for (field,attribute) in [("source_id","data-source-id"),("layer_id","data-layer-id"),("net_id","data-net-id"),("role","data-role")]
    {
        require(node.attribute(attribute) == Some(expected[field].as_str().unwrap_or_default()))?;
    }
    require(close(number(node,"stroke-width")?,edges::number(&expected["stroke_width_mm"])?))?;
    for attribute in ["fill","stroke"]
    {
        check_color(node.attribute(attribute).ok_or(MISMATCH)?,&expected[attribute])?;
    }
    let kind = expected["kind"].as_str().ok_or(MISMATCH)?;
    require(node.has_tag_name((NAMESPACE,kind)))?;
    for field in node.attributes().map(|field| field.name())
    {
        let basic = ["id","data-source-id","data-layer-id","data-net-id","data-role","fill","stroke","stroke-width"];
        let outline = ["d","fill-rule"];
        let line = ["x1","y1","x2","y2"];
        let label = ["x","y","transform","font-family","font-size","text-anchor"];
        let specific = match kind {"path" => outline.as_slice(),"line" => line.as_slice(),"text" => label.as_slice(),_ => return Err(MISMATCH)};
        require(basic.contains(&field) || specific.contains(&field))?;
    }
    match kind
    {
        "path" =>
        {
            require(node.attribute("fill-rule") == Some("evenodd"))?;
            check_path(node.attribute("d").ok_or(MISMATCH)?,&expected["loops"])
        }
        "line" =>
        {
            let a = [number(node,"x1")?,number(node,"y1")?];
            let b = [number(node,"x2")?,number(node,"y2")?];
            require(same_point(a,edges::point(&expected["start"])?) && same_point(b,edges::point(&expected["end"])?))
        }
        "text" =>
        {
            let at = [number(node,"x")?,-number(node,"y")?];
            let anchor = match expected["align"].as_str() {Some("left") => "start",Some("center") => "middle",Some("right") => "end",_ => return Err(MISMATCH)};
            let text = node.children().filter(Node::is_text).filter_map(|node| node.text()).collect::<String>();
            require(expected["text"] == text && same_point(at,edges::point(&expected["position"])?)
                && close(number(node,"font-size")?,edges::number(&expected["height_mm"])?)
                && node.attribute("text-anchor") == Some(anchor) && node.attribute("transform") == Some("scale(1,-1)")
                && node.attribute("font-family") == Some("Malgun Gothic, sans-serif"))
        }
        _ => Err(MISMATCH),
    }
}

fn check_color(actual: &str, expected: &Value) -> Result<()>
{
    if expected.is_null()
    {
        return require(actual == "none");
    }
    let hex = actual.strip_prefix('#').filter(|text| text.len() == 6 && text.is_ascii()).ok_or(MISMATCH)?;
    let channels = rows(expected)?;
    require(channels.len() == 3 && channels.iter().enumerate().all(|(index,value)| {
        u64::from_str_radix(&hex[index*2..index*2+2],16).ok() == value.as_u64() && value.is_u64()
    }))
}

fn check_path(actual: &str, expected: &Value) -> Result<()>
{
    let mut tokens = actual.split_whitespace();
    for ring in rows(expected)?
    {
        let edges = rows(ring)?;
        let first = edges.first().ok_or(MISMATCH)?;
        let start = match first["kind"].as_str()
        {
            Some("line") => edges::point(&first["start"])?,
            Some("arc") => sample_circle(first,edges::number(&first["start_deg"])?)?,
            _ => return Err(MISMATCH),
        };
        require(tokens.next() == Some("M"))?;
        let mut position = next_point(&mut tokens)?;
        require(same_point(position,start))?;
        for edge in edges
        {
            match edge["kind"].as_str()
            {
                Some("line") =>
                {
                    require(tokens.next() == Some("L") && same_point(position,edges::point(&edge["start"])?))?;
                    position = next_point(&mut tokens)?;
                    require(same_point(position,edges::point(&edge["end"])?))?;
                }
                Some("arc") =>
                {
                    position = check_arc(&mut tokens,position,edge)?;
                }
                _ => return Err(MISMATCH),
            }
        }
        require(tokens.next() == Some("Z") && same_point(position,start))?;
    }
    require(tokens.next().is_none())
}

fn check_arc(tokens: &mut std::str::SplitWhitespace<'_>, mut position: Point, edge: &Value) -> Result<Point>
{
    let start = edges::number(&edge["start_deg"])?;
    let sweep = edges::number(&edge["sweep_deg"])?;
    let radius = edges::number(&edge["radius"])?;
    require(radius > 0.0 && sweep != 0.0 && sweep.abs() <= 360.0 && same_point(position,sample_circle(edge,start)?))?;
    let count = if sweep.abs() > 180.0 {2} else {1};
    for index in 1..=count
    {
        require(tokens.next() == Some("A") && close(next_number(tokens)?,radius) && close(next_number(tokens)?,radius)
            && next_number(tokens)? == 0.0 && tokens.next() == Some("0"))?;
        let flag = if sweep > 0.0 {"1"} else {"0"};
        require(tokens.next() == Some(flag))?;
        position = next_point(tokens)?;
        let angle = start+(sweep/count as f64)*index as f64;
        require(same_point(position,sample_circle(edge,angle)?))?;
    }
    Ok(position)
}

fn sample_circle(edge: &Value, angle: f64) -> Result<Point>
{
    let [cx,cy] = edges::point(&edge["center"])?;
    let radius = edges::number(&edge["radius"])?;
    let radians = angle.to_radians();
    Ok([cx+radius*radians.cos(),cy+radius*radians.sin()])
}

fn next_point(tokens: &mut std::str::SplitWhitespace<'_>) -> Result<Point>
{
    Ok([next_number(tokens)?,next_number(tokens)?])
}

fn next_number(tokens: &mut std::str::SplitWhitespace<'_>) -> Result<f64>
{
    parse(tokens.next().ok_or(MISMATCH)?)
}

fn number(node: Node<'_,'_>, field: &str) -> Result<f64>
{
    parse(node.attribute(field).ok_or(MISMATCH)?)
}

fn parse(text: &str) -> Result<f64>
{
    text.parse::<f64>().ok().filter(|number| number.is_finite()).ok_or(MISMATCH)
}

fn close(left: f64, right: f64) -> bool
{
    (left-right).abs() <= EPSILON
}

fn same_point(a: Point, b: Point) -> bool
{
    close(a[0],b[0]) && close(a[1],b[1])
}

fn require(ok: bool) -> Result<()>
{
    if !ok
    {
        return Err(MISMATCH);
    }
    Ok(())
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief XML 특수 문자 왕복과 실제 원호 방향 변경 검출을 확인한다.
    #[test]
    fn xml_text_and_arc_direction_are_verified()
    {
        let caption = "한글 & <원문> \"주석\"";
        let page = json!({"view_box_mm":[0,0,297,210],"primitives":[
            {"kind":"path","loops":[[{"kind":"arc","center":[4,7],"radius":2,"start_deg":0,"sweep_deg":360}]],
                "source_id":"원래 윤곽","role":"geometry","stroke":[35,48,64],"stroke_width_mm":0.12,"fill":null},
            {"kind":"text","position":[18,27],"text":caption,"height_mm":3,"align":"center","role":"annotation",
                "stroke":null,"stroke_width_mm":0,"fill":[35,48,64]}
        ]});
        let raw = super::super::svg::write_page(&page).unwrap();
        let output = std::str::from_utf8(&raw).unwrap();
        assert!(output.contains("&amp; &lt;원문&gt; &quot;주석&quot;"));
        assert_eq!(read_page(&raw,&page).unwrap()["objects"],2);
        let altered = output.replacen("A 2 2 0 0 1 ","A 2 2 0 0 0 ",1);
        assert_ne!(altered,output);
        assert!(matches!(read_page(altered.as_bytes(),&page),Err(Error::Integrity(_))));
    }
}
