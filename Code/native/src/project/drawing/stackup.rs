//! @brief 고정 기판 중앙 Y에서 도체와 유전체의 실제 X-Z 절단면을 계산한다.

use super::*;

const SPAN_EPSILON_MM: f64 = 1e-9;
const ANGLE_EPSILON_DEG: f64 = 1e-9;

struct Layer<'a>
{
    source: &'a Value,
    name: &'a str,
    bottom: f64,
    thickness: f64,
}

/// @brief 단면의 도체 경계와 실제 층 두께를 같은 축척의 용지에 기록한다.
pub(super) fn layout(paper: &Paper, document: &Value, options: &Value, bounds: [f64;4], outline: &[Edge],
    geometry: &[Value], shapes: &[Value]) -> Result<Vec<Value>>
{
    let setup = &document["extensions"]["rfad.physical_setup"];
    if setup["surfaces"].as_array().is_some_and(|rows| !rows.is_empty())
        || geometry.iter().any(|row| row["kind"] == "via" && row["include_in_export"] == true)
    {
        return Err(Error::Unsupported("표면층과 관통 비아가 있는 적층 단면에는 별도의 절삭 투영이 필요합니다."));
    }
    let stack = rows(&document["stackup"])?.iter().map(|source| {
        let length = |field| crate::inspection::length_mm(document,&source[field])?
            .ok_or(Error::Geometry("적층 단면의 층 높이 또는 두께가 미정입니다."));
        let name = source["name"].as_str().ok_or(Error::Integrity("적층 단면의 고정 층 이름이 없습니다."))?;
        let thickness = length("thickness")?;
        if thickness <= 0.0
        {
            return Err(Error::Geometry("적층 단면의 층 두께는 양수여야 합니다."));
        }
        Ok(Layer {source,name,bottom:length("z_min")?,thickness})
    }).collect::<Result<Vec<_>>>()?;
    let [left,near,right,far] = bounds;
    let y = (near+far)/2.0;
    let bottom = stack.iter().map(|layer| layer.bottom).reduce(f64::min).ok_or(Error::Geometry("적층 단면에 층이 없습니다."))?;
    let top = stack.iter().map(|layer| layer.bottom+layer.thickness).reduce(f64::max).expect("고정 층이 필요합니다.");
    let cut = [left,bottom,right,top];
    let transform = SheetTransform::fit(paper,cut,false)?;
    let board_intervals = intervals([outline],y)?;
    let mut primitives = Vec::new();
    let mut dimensions = Vec::new();
    for layer in stack.iter().filter(|layer| layer.source["role"] == "dielectric")
    {
        let identity = &layer.source["id"];
        primitives.extend(board_intervals.iter().map(|span| rectangle(*span,layer,identity,identity,&Value::Null,
            [214,233,218],"",&transform)));
    }
    let frame = &document["frames"]["board"]["id"];
    for source in geometry.iter().filter(|row| row["include_in_export"] == true && row["role"] != "keepout")
    {
        if &source["frame_id"] != frame
        {
            return Err(Error::Unsupported("적층 단면은 기판 좌표계의 도체 경계를 사용합니다."));
        }
        let layer = stack.iter().find(|layer| layer.source["id"] == source["layer_id"])
            .ok_or(Error::Geometry("선택한 도체가 봉인된 기판 층에 연결되지 않았습니다."))?;
        let shape = shapes.iter().find(|row| row["id"] == source["id"])
            .ok_or(Error::Geometry("적층 단면의 도체 치수 또는 경계가 미정입니다."))?;
        let loops = edges::shape(shape)?;
        let spans = intervals(loops.iter().map(Vec::as_slice),y)?;
        if spans.is_empty()
        {
            continue;
        }
        let name = shape["label"].as_str().unwrap_or_default();
        primitives.extend(spans.into_iter().map(|span| rectangle(span,layer,&source["id"],&source["layer_id"],
            &source["net_id"],COPPER,name,&transform)));
        if options["dimensions"] == true
        {
            dimensions.extend(dimensions::rows(document,source,shape)?);
        }
    }
    let label = format!("실제 X-Z 절단면 / Y={} mm / 두께 과장 없음",display_significant_number(y,9));
    let legend = stack.iter().map(|layer| format!("{}: z={} mm, t={} mm",layer.name,display_significant_number(layer.bottom,9),
        display_significant_number(layer.thickness,9))).collect::<Vec<_>>();
    paper_pages(paper,cut,&label,&transform,options,Legend::Section(legend),primitives,dimensions)
}

fn rectangle([left,right]: Point, layer: &Layer<'_>, source: &Value, identity: &Value, net: &Value,
    fill: [u8;3], name: &str, transform: &SheetTransform) -> Value
{
    let [lower,upper] = [layer.bottom,layer.bottom+layer.thickness];
    let vertices = [[left,lower],[right,lower],[right,upper],[left,upper]];
    let edges = std::array::from_fn::<_,4,_>(|index| Edge::Line {start:vertices[index],end:vertices[(index+1)%4]});
    path(&[&edges],source,identity,net,Some(fill),name,transform)
}

/// @brief 닫힌 경계와 단면선의 교점에서 짝홀수 규칙으로 채워진 X 구간을 구한다.
fn intervals<'a>(loops: impl IntoIterator<Item=&'a [Edge]>, y: f64) -> Result<Vec<Point>>
{
    let mut x = Vec::new();
    for edge in loops.into_iter().flatten()
    {
        match *edge
        {
            Edge::Line {start:a,end:b} =>
            {
                if (a[1] > y) != (b[1] > y)
                {
                    x.push(a[0]+(y-a[1])*(b[0]-a[0])/(b[1]-a[1]));
                }
            }
            Edge::Arc {center:[cx,cy],radius,start,sweep} =>
            {
                let offset = (y-cy)/radius;
                if offset.abs() < 1.0
                {
                    let angle = offset.asin().to_degrees();
                    for angle in [angle,180.0-angle]
                    {
                        if crosses(angle,start,sweep)
                        {
                            x.push(cx+radius*angle.to_radians().cos());
                        }
                    }
                }
            }
        }
    }
    x.sort_by(f64::total_cmp);
    if !x.len().is_multiple_of(2)
    {
        return Err(Error::Geometry("닫힌 도체 경계의 실제 단면 교점이 짝을 이루지 않습니다."));
    }
    Ok(x.chunks_exact(2).filter(|span| span[1]-span[0] > SPAN_EPSILON_MM).map(|span| [span[0],span[1]]).collect())
}

/// @brief 원호의 끝이 단면에 놓일 때 두 선의 같은 쪽 교점만 짝으로 처리한다.
fn crosses(angle: f64, start: f64, sweep: f64) -> bool
{
    let direction = sweep.signum();
    let sweep = sweep.abs();
    if sweep == 360.0
    {
        return true;
    }
    let delta = ((angle-start)*direction).rem_euclid(360.0);
    let stride = angle.to_radians().cos()*direction;
    if delta <= ANGLE_EPSILON_DEG || delta >= 360.0-ANGLE_EPSILON_DEG
    {
        stride > 0.0
    }
    else if (delta-sweep).abs() <= ANGLE_EPSILON_DEG
    {
        stride < 0.0
    }
    else
    {
        delta < sweep
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 같은 단면 위의 원호 연결점과 반대 방향 구멍의 폭을 한 번만 센다.
    #[test]
    fn joined_arcs_and_hole_yield_two_spans()
    {
        let outer = [Edge::Arc {center:[0.0,0.0],radius:2.0,start:0.0,sweep:180.0},
            Edge::Arc {center:[0.0,0.0],radius:2.0,start:180.0,sweep:180.0}];
        let hole = [Edge::Arc {center:[0.0,0.0],radius:1.0,start:0.0,sweep:-360.0}];
        assert_eq!(intervals([outer.as_slice(),hole.as_slice()],0.0).unwrap(),[[-2.0,-1.0],[1.0,2.0]]);
        assert!(intervals([outer.as_slice(),hole.as_slice()],2.0).unwrap().is_empty());
    }
}
