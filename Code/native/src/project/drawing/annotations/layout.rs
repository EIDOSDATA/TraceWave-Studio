//! @brief 검토한 참조 치수와 개별 가공 홀을 실제 종이 밀리미터에 놓는다.

mod aligned;

pub(in crate::project::drawing) use aligned::aligned_layout;

use super::{Settings, Style, evaluation::Evaluation};
use crate::project::drawing::{BLUE, Paper, Point, SheetTransform, display_significant_number, edges, page, rows, rule, text};
use crate::{Error, Result};
use serde_json::{Value,json};
use std::collections::BTreeSet;

const EPSILON: f64 = 1e-7;

fn distance(a: Point, b: Point) -> f64
{
    (b[0]-a[0]).hypot(b[1]-a[1])
}

fn number(value: f64) -> String
{
    display_significant_number(value,9)
}

fn value_or_missing(value: Option<f64>) -> String
{
    value.map_or_else(|| "미정".to_owned(),number)
}

fn bound(mut primitive: Value, source: Option<&Value>, key: Option<&Value>) -> Value
{
    if let Some(source) = source
    {
        primitive["source_id"] = source.clone();
    }
    if let Some(key) = key
    {
        primitive["dimension_key"] = key.clone();
    }
    primitive
}

fn marked_rule(a: Point, b: Point, row: &Value) -> Value
{
    bound(rule(a,b,BLUE,0.18),Some(&row["source_id"]),Some(&row["dimension_key"]))
}

fn dimension_line(primitives: &mut Vec<Value>, a: Point, b: Point, row: &Value)
{
    let length = distance(a,b);
    if length <= EPSILON
    {
        return;
    }
    let normal = [(a[1]-b[1])/length,(b[0]-a[0])/length];
    primitives.push(marked_rule(a,b,row));
    for [x,y] in [a,b]
    {
        primitives.push(marked_rule([x-0.8*normal[0],y-0.8*normal[1]],[x+0.8*normal[0],y+0.8*normal[1]],row));
    }
}

fn cross(primitives: &mut Vec<Value>, [x,y]: Point, radius: f64, source: Option<&Value>, key: Option<&Value>)
{
    primitives.extend([bound(rule([x-radius,y],[x+radius,y],BLUE,0.18),source,key),
        bound(rule([x,y-radius],[x,y+radius],BLUE,0.18),source,key)]);
}

/// @brief 기준점, 홀 중심, 외곽과 연관 도형에 원본 ID를 가진 주석을 그린다.
pub(in crate::project::drawing) fn reference_layout(primitives: &mut Vec<Value>, evaluated: &Evaluation, settings: &Settings,
    transform: &SheetTransform,[left,bottom,right,top]: [f64;4]) -> Result<Vec<String>>
{
    let inside = |[x,y]: Point| (left..=right).contains(&x) && (bottom..=top).contains(&y);
    let mut notes = vec![format!("{} / 모델 mm",settings.style.name())];
    if let Some(datum) = evaluated.datum
    {
        notes.push(format!("기준점 X {}, Y {}",number(datum[0]),number(datum[1])));
        if inside(datum)
        {
            let position = transform.point(datum);
            cross(primitives,position,2.2,None,None);
            primitives.push(text(position[0]+2.6,position[1]-2.0,"0",2.1,"left"));
        }
    }
    let mut marked = BTreeSet::new();
    let mut linear = 0;
    let mut radial = 0;
    for row in &evaluated.dimensions
    {
        let source = &row["source_id"];
        let key = &row["dimension_key"];
        let kind = row["kind"].as_str().ok_or(Error::Integrity("참조 치수의 종류가 없습니다."))?;
        let mut title = row["title"].as_str().unwrap_or_default().to_owned();
        let anchors = rows(&row["anchors_mm"])?.iter().map(edges::point).collect::<Result<Vec<_>>>()?;
        if kind == "hole"
        {
            let [origin,center] = <[Point;2]>::try_from(anchors).map_err(|_| Error::Integrity("홀 중심의 두 기준점이 필요합니다."))?;
            let [a,b] = [transform.point(origin),transform.point(center)];
            if settings.style != Style::Ordinate && inside(origin)
            {
                let elbow = [b[0],a[1]];
                dimension_line(primitives,a,elbow,row);
                dimension_line(primitives,elbow,b,row);
            }
            cross(primitives,b,1.35,Some(source),Some(key));
            let title_start = title.split(" / ").next().unwrap_or_default();
            primitives.push(bound(text(b[0]+1.7,b[1]+1.3,title_start,2.25,"left"),Some(source),Some(key)));
            marked.insert(source.as_str().unwrap_or_default());
            let [x,y] = edges::point(&row["value"])?;
            notes.push(format!("{title}  X {}, Y {} mm",number(x),number(y)));
            continue;
        }
        let actual = format!("{} {}",number(edges::number(&row["value"])?),row["unit"].as_str().unwrap_or_default());
        if matches!(kind,"board_x" | "board_y")
        {
            let [from,to] = <[Point;2]>::try_from(anchors).map_err(|_| Error::Integrity("외곽 치수의 두 기준점이 필요합니다."))?;
            let [a,b] = [transform.point(from),transform.point(to)];
            let (p,q,position,align) = if kind == "board_x"
            {
                let y = transform.point([left,top])[1]+4.0;
                ([a[0],y],[b[0],y],[(a[0]+b[0])/2.0,y+1.5],"center")
            }
            else
            {
                let x = transform.point([left,bottom])[0].min(transform.point([right,bottom])[0])-4.0;
                ([x,a[1]],[x,b[1]],[x+1.8,(a[1]+b[1])/2.0],"left")
            };
            for (start,end) in [(a,p),(b,q)]
            {
                if distance(start,end) > EPSILON
                {
                    primitives.push(marked_rule(start,end,row));
                }
            }
            dimension_line(primitives,p,q,row);
            primitives.push(bound(text(position[0],position[1],&actual,2.35,align),Some(source),Some(key)));
        }
        else if matches!(kind,"radial" | "linear") && anchors.iter().copied().all(inside)
        {
            let [start,end] = <[Point;2]>::try_from(anchors).map_err(|_| Error::Integrity("선형 참조에 두 기준점이 필요합니다."))?;
            let [mut a,mut b] = [transform.point(start),transform.point(end)];
            let mark = if kind == "linear"
            {
                linear += 1;
                let length = distance(a,b);
                if length > EPSILON
                {
                    let normal = [(b[1]-a[1])/length,(a[0]-b[0])/length];
                    let [p,q] = [a,b].map(|[x,y]| [x+3.0*normal[0],y+3.0*normal[1]]);
                    primitives.extend([marked_rule(a,p,row),marked_rule(b,q,row)]);
                    [a,b] = [p,q];
                }
                format!("D{linear}")
            }
            else
            {
                radial += 1;
                format!("R{radial}")
            };
            dimension_line(primitives,a,b,row);
            primitives.push(bound(text((a[0]+b[0])/2.0+1.4,(a[1]+b[1])/2.0+1.6,&mark,2.3,"left"),Some(source),Some(key)));
            title = format!("{mark} {title}");
        }
        notes.push(format!("{title} = {actual}"));
    }
    if settings.hole_table
    {
        for hole in evaluated.holes.iter().filter(|hole| !marked.contains(hole.id.as_str().unwrap_or_default()))
        {
            let [x,y] = transform.point(hole.center);
            cross(primitives,[x,y],1.35,Some(&hole.id),None);
            primitives.push(bound(text(x+1.7,y+1.3,&hole.mark,2.25,"left"),Some(&hole.id),None));
        }
    }
    Ok(notes)
}

/// @brief 각 홀의 완성 치수와 미정 공구, 기준 좌표를 원본 ID가 있는 표로 발행한다.
pub(in crate::project::drawing) fn hole_table_pages(paper: &Paper, evaluated: &Evaluation) -> Vec<Value>
{
    let [width,height] = [paper.width,paper.height];
    let capacity = ((height-95.0)/6.0).floor().max(1.0) as usize;
    let columns = [14.0,29.0,59.0,85.0,111.0,140.0,166.0];
    let labels = ["기호","형상","X (mm)","Y (mm)","완성 (mm)","공구 (mm)","도금"];
    let datum = evaluated.datum.map_or_else(|| "기준점 확인 필요".to_owned(),|[x,y]| format!("기판 기준점 X {}, Y {} mm",number(x),number(y)));
    let datum = format!("{datum} / 중심 좌표는 기준점 대비");
    let mut pages = Vec::new();
    for offset in (0..evaluated.holes.len().max(1)).step_by(capacity)
    {
        let mut primitives = vec![text(14.0,height-15.0,"홀 표",4.0,"left"),text(14.0,height-24.0,&datum,2.8,"left"),
            text(14.0,height-31.0,"슬롯 완성 치수는 폭 x 전체 길이 / 각 행의 수량은 1",2.7,"left")];
        primitives.extend(columns.into_iter().zip(labels).map(|(x,label)| text(x,height-41.0,label,2.8,"left")));
        primitives.push(rule([12.0,height-43.0],[width-12.0,height-43.0],BLUE,0.18));
        if evaluated.holes.is_empty()
        {
            primitives.push(text(14.0,height-50.0,"이 뷰에 표시할 홀이 없습니다.",2.8,"left"));
        }
        for (index,hole) in evaluated.holes.iter().skip(offset).take(capacity).enumerate()
        {
            let [x,y] = evaluated.datum.map_or_else(|| ["미정".to_owned(),"미정".to_owned()],
                |[x,y]| [number(hole.center[0]-x),number(hole.center[1]-y)]);
            let kind = match hole.kind.as_str() {"circle" => "원형","slot" => "슬롯","via" => "비아",kind => kind};
            let finished = value_or_missing(hole.finished);
            let finished = match hole.length {Some(length) => format!("{finished} x {}",number(length)),None => finished};
            let plating = match hole.plating.as_str() {"unplated" => "비도금","plated" => "도금",_ => "미정"};
            let fields = [hole.mark.clone(),kind.to_owned(),x,y,finished,value_or_missing(hole.tool),plating.to_owned()];
            primitives.extend(columns.into_iter().zip(fields).map(|(x,text_value)| {
                bound(text(x,height-49.0-6.0*index as f64,&text_value,2.55,"left"),Some(&hole.id),None)
            }));
        }
        let mut sheet = page(width,height,Vec::new(),primitives);
        sheet["page_role"] = json!("hole_table");
        pages.push(sheet);
    }
    pages
}
