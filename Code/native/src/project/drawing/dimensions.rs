//! @brief 기술 도면에 연결한 원래 수량, 유도 치수와 기준점을 보존한다.

use super::{edges, rows as array, display_significant_number};
use crate::{Error,Result};
use serde_json::{Value,json};

type Point = edges::Point;

pub(super) fn rows(document: &Value, source: &Value, shape: &Value) -> Result<Vec<Value>>
{
    let mut output = Vec::new();
    let name = shape["label"].as_str().unwrap_or_default();
    let label = Row {source:&source["id"],name,prefix:"geometry"};
    match shape["kind"].as_str()
    {
        Some("line_path") =>
        {
            let start = edges::point(&shape["start"])?;
            let end = edges::point(&shape["end"])?;
            let anchors = [start,end];
            output.push(label.derived("line.length","중심선 길이",distance(start,end),"mm",&anchors));
            output.push(label.direct(document,"line.width","선폭","width",&source["width"],&shape["width"],"mm",&anchors)?);
        }
        Some("pad") =>
        {
            let anchors = [edges::point(&shape["center"])?];
            if shape["pad_shape"] == "circle"
            {
                output.push(label.direct(document,"pad.diameter","패드 지름","size.0",&source["size"][0],&shape["size"][0],"mm",&anchors)?);
            }
            else
            {
                output.push(label.direct(document,"pad.width","패드 폭","size.0",&source["size"][0],&shape["size"][0],"mm",&anchors)?);
                output.push(label.direct(document,"pad.height","패드 높이","size.1",&source["size"][1],&shape["size"][1],"mm",&anchors)?);
                output.push(label.direct(document,"pad.rotation","패드 회전각","rotation",&source["rotation"],&shape["rotation"],"deg",&anchors)?);
            }
        }
        Some("arc_path") =>
        {
            let center = edges::point(&shape["center"])?;
            let radius = edges::number(&shape["radius"])?;
            let angle = edges::number(&shape["start_angle"])?.to_radians();
            let sweep = edges::number(&shape["sweep_angle"])?.to_radians();
            let anchors = [center];
            let endpoint = [center[0]+radius*angle.cos(),center[1]+radius*angle.sin()];
            output.push(label.direct(document,"arc.radius","중심선 반지름","radius",&source["radius"],&shape["radius"],"mm",&[center,endpoint])?);
            output.push(label.direct(document,"arc.width","선폭","width",&source["width"],&shape["width"],"mm",&anchors)?);
            output.push(label.direct(document,"arc.start_angle","시작각","start_angle",&source["start_angle"],&shape["start_angle"],"deg",&anchors)?);
            output.push(label.direct(document,"arc.sweep_angle","부호 있는 회전량","sweep_angle",&source["sweep_angle"],&shape["sweep_angle"],"deg",&anchors)?);
            output.push(label.derived("arc.length","중심선 원호 길이",radius*sweep.abs(),"mm",&anchors));
        }
        Some("planar_region") =>
        {
            let contour = array(&shape["outer"])?.iter().map(edges::point).collect::<Result<Vec<_>>>()?;
            let (mut area,mut perimeter) = loop_measures(&contour);
            for hole in array(&shape["holes"])?
            {
                let points = array(hole)?.iter().map(edges::point).collect::<Result<Vec<_>>>()?;
                let (hole_area,hole_perimeter) = loop_measures(&points);
                area -= hole_area;
                perimeter += hole_perimeter;
            }
            let anchor = contour.first().ok_or(Error::Geometry("도체 영역의 기준점이 없습니다."))?;
            output.push(label.derived("region.area","구멍을 뺀 도체 면적",area,"mm^2",&[*anchor]));
            output.push(label.derived("region.perimeter","구멍 포함 경계 길이",perimeter,"mm",&[*anchor]));
        }
        Some("via") =>
        {
            let anchors = [edges::point(&shape["center"])?];
            for (key,display) in [("finished_hole_diameter","완성 구멍 지름"),("plating_thickness","도금 두께"),
                ("tool_hole_diameter","드릴 지름")]
            {
                output.push(label.bound(document,&format!("via.{key}"),display,key,&source[key],shape[key].as_f64(),"mm",&anchors)?);
            }
        }
        _ => return Err(Error::Unsupported("이 도형의 연관 도면 치수를 표시할 수 없습니다.")),
    }
    Ok(output)
}

struct Row<'a>
{
    source: &'a Value,
    name: &'a str,
    prefix: &'static str,
}

impl Row<'_>
{
    fn derived(&self, key: &str, label: &str, value: f64, unit: &str, anchors: &[Point]) -> Value
    {
        let displayed = display_significant_number(value,9);
        json!({"source_id":self.source,"dimension_key":key,"text":format!("{} / {label}: {displayed} {unit}",self.name),
            "value":value,"unit":unit,"status":"derived","anchors_mm":anchors,"field_path":null,"parameter_id":null,"source_refs":[]})
    }

    fn direct(&self, document: &Value, key: &str, label: &str, field: &str, raw: &Value, shown: &Value, unit: &str,
        anchors: &[Point]) -> Result<Value>
    {
        self.bound(document,key,label,field,raw,Some(edges::number(shown)?),unit,anchors)
    }

    fn bound(&self, document: &Value, key: &str, label: &str, field: &str, raw: &Value, shown: Option<f64>, unit: &str,
        anchors: &[Point]) -> Result<Value>
    {
        let parameter = &raw["parameter_id"];
        let quantity = if let Some(id) = parameter.as_str() {&document["parameters"][id]["quantity"]} else {raw};
        if !quantity.is_object()
        {
            return Err(Error::Integrity("도면 치수의 원래 수량이 없습니다."));
        }
        let display = shown.map_or_else(|| "미정".to_owned(), |value| format!("{} {unit}",display_significant_number(value,9)));
        let id = self.source.as_str().ok_or(Error::Integrity("도면 치수의 원본 식별자가 없습니다."))?;
        Ok(json!({"source_id":id,"dimension_key":key,"text":format!("{} / {label}: {display}",self.name),
            "value":shown,"unit":unit,"status":quantity["status"],"anchors_mm":anchors,
            "field_path":format!("{}.{id}.{field}",self.prefix),"parameter_id":parameter,"source_refs":quantity["source_refs"]}))
    }
}

/// @brief 절삭부와 제조 홀의 완성 치수, 공구값, 도금 두께를 원래 수량과 연결한다.
pub(super) fn mechanical(document: &Value, prefix: &'static str, source: &Value, projected: &Value) -> Result<Vec<Value>>
{
    let name = source["name"].as_str().ok_or(Error::Integrity("절삭 또는 제조 홀의 원본 이름이 없습니다."))?;
    let row = Row {source:&source["id"],name,prefix};
    let mut output = Vec::new();
    for (field,projected_field,label,unit) in [("diameter","diameter_mm","완성 지름","mm"),
        ("finished_length","finished_length_mm","완성 전체 길이","mm"),("finished_width","finished_width_mm","완성 폭","mm"),
        ("rotation","rotation_deg","회전각","deg")]
    {
        if let Some(raw) = source["shape"].get(field)
        {
            let field = format!("shape.{field}");
            output.push(row.direct(document,&format!("mechanical.{field}"),label,&field,raw,&projected["shape"][projected_field],unit,&[])?);
        }
    }
    if let Some(tool) = source.get("tool_diameter")
    {
        output.push(row.bound(document,"mechanical.tool_diameter","실제 공구 지름","tool_diameter",tool,
            projected["tool_diameter_mm"].as_f64(),"mm",&[])?);
        output.push(row.bound(document,"mechanical.plating.thickness","도금 두께","plating.thickness",
            &source["plating"]["thickness"],projected["plating_thickness_mm"].as_f64(),"mm",&[])?);
    }
    Ok(output)
}

fn distance(a: Point, b: Point) -> f64
{
    (a[0]-b[0]).hypot(a[1]-b[1])
}

fn loop_measures(points: &[Point]) -> (f64,f64)
{
    let mut twice_area = 0.0;
    let mut perimeter = 0.0;
    for (&a,&b) in points.iter().zip(points.iter().cycle().skip(1))
    {
        twice_area += a[0]*b[1]-a[1]*b[0];
        perimeter += distance(a,b);
    }
    (twice_area.abs()/2.0,perimeter)
}
