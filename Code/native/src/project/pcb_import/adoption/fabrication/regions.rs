//! @brief 명시 양극성 동박과 절연 구멍을 기존 영역과 대조한다.

use super::*;
use crate::project::pcb_import::manufacturing::regions::polygon;
use geo::{Area,Validation};

type Boundary = Vec<[i64;2]>;

/// @brief 같은 외곽의 영역은 원래 넷과 구멍까지 일치할 때 기존 ID를 사용한다.
pub(super) fn append(store: &mut Store<'_>, mapping: &Mapping<'_>, items: &[Value]) -> Result<()>
{
    for item in items
    {
        let source = field(&item["source_id"])?;
        let layer = conductor(store.document,mapping,field(&item["layer"])?)?;
        let net = mapping.net(source_net(item)?)?.ok_or(Error::Conflict("채움 동박에는 대응할 대상 넷을 지정하십시오."))?;
        let outline = read_loop(&item["outer_mm"],model::read_point)?;
        let holes = rows(&item["holes_mm"])?.iter().map(|hole| read_loop(hole,model::read_point)).collect::<Result<Vec<_>>>()?;
        let shape = std::iter::once(outline.clone()).chain(holes.iter().cloned()).collect();
        if !polygon(shape).is_some_and(|region| region.is_valid() && region.unsigned_area() > 0.0)
        {
            return Err(Error::Geometry("제조 원문의 채움 외곽이나 절연 구멍이 닫힌 유효 경계가 아닙니다."));
        }
        let matched = match_region(store.document,store.frame,layer,net,&outline,&holes)?;
        if let Some(id) = matched
        {
            store.bind(source,"geometry",id);
        }
        else
        {
            let reference = model::reference(store.upload,source);
            let coordinates = |points: Vec<Point>| points.into_iter().map(|xy| model::point(xy,&reference)).collect::<Vec<_>>();
            let mut row = model::geometry(store.frame,"planar_region",layer,Some(net));
            row["outer"] = json!(coordinates(outline));
            row["holes"] = json!(holes.into_iter().map(coordinates).collect::<Vec<_>>());
            store.append(Section::Geometry,source,"",row)?;
        }
    }
    Ok(())
}

fn match_region(document: &Value, frame: Uuid, layer: &str, net: &str, outline: &[Point], holes: &[Vec<Point>])
    -> Result<Option<Uuid>>
{
    let boundary = key(outline);
    let frame = json!(frame);
    let read = |value| read_loop(value,|point| stored_point(document,point));
    let mut matches = rows(&document["geometry"])?.iter().filter(|row| {
        row["kind"] == "planar_region" && row["layer_id"] == layer && row["frame_id"] == frame
            && read(&row["outer"]).is_ok_and(|points| key(&points) == boundary)
    });
    let Some(first) = matches.next() else
    {
        return Ok(None);
    };
    let mut expected = holes.iter().map(|hole| key(hole)).collect::<Vec<_>>();
    expected.sort();
    let saved = rows(&first["holes"])?.iter().map(|hole| read(hole).map(|points| key(&points))).collect::<Result<Vec<_>>>();
    if matches.next().is_some() || first["net_id"] != net || !saved.is_ok_and(|mut values| {
        values.sort();
        values == expected
    })
    {
        return Err(Error::Conflict("같은 외곽의 기존 동박과 넷 또는 절연 구멍이 다릅니다."));
    }
    Ok(Some(identity(&first["id"])?))
}

fn read_loop(value: &Value, read: impl Fn(&Value) -> Result<Point>) -> Result<Vec<Point>>
{
    rows(value)?.iter().map(read).collect()
}

/// @brief 1 nm 격자의 경계에서 공선 중간점, 시작점, 순회방향을 정규화한다.
fn key(points: &[Point]) -> Boundary
{
    if points.len() < 3
    {
        return Vec::new();
    }
    let points = points.iter().map(|point| point.map(|v| (v*1e6).round_ties_even() as i64)).collect::<Vec<_>>();
    let len = points.len();
    let mut simplified = Vec::new();
    for index in 0..len
    {
        let (a,b,c) = (points[(index+len-1)%len],points[index],points[(index+1)%len]);
        if i128::from(b[0]-a[0])*i128::from(c[1]-b[1]) != i128::from(b[1]-a[1])*i128::from(c[0]-b[0])
        {
            simplified.push(b);
        }
    }
    if simplified.len() < 3
    {
        return Vec::new();
    }
    let normalize = |values: &mut Boundary| {
        let start = values.iter().enumerate().min_by_key(|(_,point)| *point).map(|(index,_)| index).expect("유효 폐곡선");
        values.rotate_left(start);
    };
    normalize(&mut simplified);
    let mut reversed = simplified.iter().rev().copied().collect();
    normalize(&mut reversed);
    simplified.min(reversed)
}
