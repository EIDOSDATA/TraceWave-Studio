//! @brief 종이 고정 위치를 원본 앵커와 연결하고 치수 DTO를 만든다.

use super::{Evaluation, Settings, Style, bound, cross, number};
use super::super::{Placement, placement::{self, Group, Kind, Part, TEXT_HEIGHT, fixed_label}};
use crate::project::drawing::{BLUE, Point, SheetTransform, edges, rows, rule, text};
use crate::{Error, Result};
use serde_json::{Value,json};
use std::collections::BTreeSet;

/// @brief 원본 모델 좌표에서 치수선을 시작하고 종이 위에 정렬된 벡터를 만든다.
pub(in crate::project::drawing) fn aligned_layout(primitives: &mut Vec<Value>, evaluated: &mut Evaluation, settings: &Settings,
    placement: &Placement, transform: &SheetTransform, [left,bottom,right,top]: [f64;4], circle: bool)
    -> Result<(Vec<String>,Value)>
{
    let [x,y,w,h] = transform.rect;
    let plot = [x,y,x+w,y+h];
    let inside = |[x,y]: Point| (left..=right).contains(&x) && (bottom..=top).contains(&y);
    let mut notes = vec![format!("{} / 모델 mm",settings.style.name())];
    let mut fixed = Vec::new();
    if let Some(datum) = evaluated.datum
    {
        notes.push(format!("기준점 X {}, Y {}",number(datum[0]),number(datum[1])));
        if inside(datum)
        {
            let [x,y] = transform.point(datum);
            cross(primitives,[x,y],2.1,None,None);
            let label = [x-2.5,y-3.2];
            primitives.push(text(label[0],label[1],"0",2.1,"center"));
            fixed.push(fixed_label(label,"0"));
        }
    }
    let mut groups = Vec::new();
    let mut marked = BTreeSet::new();
    let mut linear = 0;
    let mut radial = 0;
    for row in &evaluated.dimensions
    {
        let source = &row["placement_source_id"];
        let key = row["dimension_key"].as_str().ok_or(Error::Integrity("배치할 치수 키가 없습니다."))?;
        let mut title = row["title"].as_str().unwrap_or_default().to_owned();
        let raw = rows(&row["anchors_mm"])?.iter().map(edges::point).collect::<Result<Vec<_>>>()?;
        if row["kind"] == "hole"
        {
            let [origin,center] = <[Point;2]>::try_from(raw).map_err(|_| Error::Integrity("홀 중심의 두 기준점이 필요합니다."))?;
            let [a,b] = [origin,center].map(|point| transform.point(point));
            let [x,y] = edges::point(&row["value"])?;
            notes.push(format!("{title}  X {}, Y {} mm",number(x),number(y)));
            cross(primitives,b,1.25,Some(source),None);
            marked.insert(source.as_str().unwrap_or_default());
            let label = title.split(" / ").next().unwrap_or_default().to_owned();
            groups.push(Group {source,key,title,label,kind:Kind::Hole,anchors:[a,b],
                projected:settings.style != Style::Ordinate && inside(origin),preferred:[b[0]+5.0,b[1]+8.0]});
            continue;
        }

        let actual = format!("{} {}",number(edges::number(&row["value"])?),row["unit"].as_str().unwrap_or_default());
        let kind = match row["kind"].as_str()
        {
            Some("board_x") => Some(Kind::BoardX),
            Some("board_y") => Some(Kind::BoardY),
            Some("radial") => Some(Kind::Radial),
            Some("linear") => Some(Kind::Linear),
            _ => None,
        };
        let anchors = <[Point;2]>::try_from(raw).ok().filter(|pair| pair.iter().copied().all(inside));
        let mut label = actual.clone();
        if anchors.is_some()
        {
            let mark = match kind
            {
                Some(Kind::Radial) =>
                {
                    radial += 1;
                    format!("R{radial}")
                }
                Some(Kind::Linear) =>
                {
                    linear += 1;
                    format!("D{linear}")
                }
                _ => String::new(),
            };
            if !mark.is_empty()
            {
                title = format!("{mark} {title}");
                label = format!("{mark} {label}");
            }
        }
        notes.push(format!("{title} = {actual}"));
        let (Some(kind),Some(pair)) = (kind,anchors) else
        {
            continue;
        };
        let [a,b] = pair.map(|point| transform.point(point));
        let center = [(a[0]+b[0])/2.0,(a[1]+b[1])/2.0];
        let preferred = match kind
        {
            Kind::BoardX => [center[0],transform.point([left,top])[1]+9.0],
            Kind::BoardY => [transform.point([left,bottom])[0].min(transform.point([right,bottom])[0])-14.0,center[1]],
            Kind::Radial => [b[0]+9.0,b[1]+8.0],
            _ => [center[0],center[1]+7.0],
        };
        groups.push(Group {source,key,title,label,kind,anchors:[a,b],projected:true,preferred});
    }
    if settings.hole_table
    {
        for hole in evaluated.holes.iter().filter(|hole| !marked.contains(hole.id.as_str().unwrap_or_default()))
        {
            let [x,y] = transform.point(hole.center);
            cross(primitives,[x,y],1.25,Some(&hole.id),None);
            let label = [x+3.0,y+1.6];
            primitives.push(bound(text(label[0],label[1],&hole.mark,2.25,"center"),Some(&hole.id),None));
            fixed.push(fixed_label(label,&hole.mark));
        }
    }
    let active_view = settings.view["layer_id"].as_str().unwrap_or("outline");
    let pins = placement.pins.iter().filter(|pin| pin.view_id == active_view);
    let rim = circle.then(||
    {
        let center = transform.point([f64::midpoint(left, right), f64::midpoint(bottom, top)]);
        placement::Rim::new(center, (right - left) * transform.scale * 0.5)
    });
    let (arranged,summary) = placement::arrange(&groups,plot,pins,&fixed,rim);
    evaluated.report["placement"] = summary;
    let mut items = Vec::with_capacity(arranged.len());
    for (group,item) in groups.iter().zip(arranged)
    {
        let key = json!(group.key);
        for segment in item.segments
        {
            let width = if segment.part == Part::Extension {0.15} else {0.22};
            let mut primitive = bound(rule(segment.a,segment.b,BLUE,width),Some(group.source),Some(&key));
            primitive["placement_part"] = json!(segment.part.name());
            primitives.push(primitive);
        }
        let [x,y] = item.point;
        let mut primitive = bound(text(x,y,&group.label,TEXT_HEIGHT,"center"),Some(group.source),Some(&key));
        primitive["placement_part"] = json!("label");
        primitives.push(primitive);
        let [left,bottom,right,top] = item.label;
        let pin_bounds = [plot[0]+x-left+0.01,plot[1]+y-bottom+0.01,plot[2]+x-right-0.01,plot[3]+y-top-0.01];
        items.push(json!({"source_id":group.source,"key":group.key,"title":group.title,"label":group.label,
            "point_mm":item.point,"label_box":item.label,"pinned":item.pinned,"pin_bounds_mm":pin_bounds}));
    }
    Ok((notes,json!({"bounds_mm":plot,"items":items})))
}
