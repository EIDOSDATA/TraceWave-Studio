//! @brief 고정 기판 중앙 Y에서 도체와 유전체의 실제 X-Z 절단면을 계산한다.

use super::*;

const SPAN_EPSILON_MM: f64 = 1e-9;

struct Layer<'a>
{
    source: &'a Value,
    name: &'a str,
    bottom: f64,
    thickness: f64,
}

impl Layer<'_>
{
    fn height(&self) -> [f64;2]
    {
        [self.bottom,self.bottom+self.thickness]
    }
}

/// @brief 단면의 도체 경계와 실제 층 두께를 같은 축척의 용지에 기록한다.
pub(super) fn layout(paper: &Paper, document: &Value, options: &Value, bounds: [f64;4], outline: &[Edge],
    geometry: &[Value], shapes: &[Value], mechanical: &mechanical::Mechanical<'_>, vias: &[via::Via<'_>]) -> Result<Vec<Value>>
{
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
    let projected = crate::cadrun::drawing_surfaces(document,[bottom,top])?;
    let surfaces = projected.iter().map(|surface| {
        let lower = edges::number(&surface["z_min_mm"])?;
        let upper = lower+edges::positive(&surface["thickness_mm"])?;
        Ok((surface,[lower,upper]))
    }).collect::<Result<Vec<_>>>()?;
    let [bottom_extent,top_extent] = surfaces.iter().fold([bottom,top],|[bottom,top],(_, [lower,upper])| {
        [bottom.min(*lower),top.max(*upper)]
    });
    let cut = [left,bottom_extent,right,top_extent];
    let transform = SheetTransform::fit(paper,cut,false)?;
    let mut primitives = Vec::new();
    let mut dimensions = Vec::new();
    for layer in stack.iter().filter(|layer| layer.source["role"] == "dielectric")
    {
        let identity = &layer.source["id"];
        let board = mechanical.apply(via::drill(vec![outline.to_vec()],vias,layer.source)?,false)?;
        let board_intervals = intervals(board.iter().map(Vec::as_slice),y)?;
        primitives.extend(board_intervals.into_iter().map(|span| rectangle(span,layer.height(),identity,identity,&Value::Null,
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
        let (spans,height,layer_id) = if source["kind"] == "via"
        {
            let barrel = vias.iter().find(|via| via.source["id"] == source["id"])
                .ok_or(Error::Integrity("봉인 원본에서 투영한 비아를 찾을 수 없습니다."))?;
            (intervals(barrel.loops(),y)?,barrel.height,&Value::Null)
        }
        else
        {
            let loops = mechanical.apply(via::drill(edges::shape(shape)?,vias,layer.source)?,false)?;
            (intervals(loops.iter().map(Vec::as_slice),y)?,layer.height(),&source["layer_id"])
        };
        if spans.is_empty()
        {
            continue;
        }
        let name = shape["label"].as_str().unwrap_or_default();
        primitives.extend(spans.into_iter().map(|span| rectangle(span,height,&source["id"],layer_id,
            &source["net_id"],COPPER,name,&transform)));
        if options["dimensions"] == true
        {
            dimensions.extend(dimensions::rows(document,source,shape)?);
        }
    }
    for hole in mechanical.plated()
    {
        let spans = intervals(hole.loops,y)?;
        primitives.extend(spans.into_iter().map(|span| rectangle(span,[bottom,top],hole.id,&Value::Null,hole.net,COPPER,hole.name,&transform)));
    }
    for (surface,height) in surfaces
    {
        let object = &surface["id"];
        let spans = surface_spans(surface,outline,mechanical,y)?;
        primitives.extend(spans.into_iter().map(|span| rectangle(span,height,object,&Value::Null,&Value::Null,
            [181,198,224],"",&transform)));
    }
    if options["dimensions"] == true
    {
        dimensions.extend(mechanical.dimensions(document,false)?);
    }
    let label = format!("실제 X-Z 절단면 / Y={} mm / 두께 과장 없음",display_significant_number(y,9));
    let legend = stack.iter().map(|layer| format!("{}: z={} mm, t={} mm",layer.name,display_significant_number(layer.bottom,9),
        display_significant_number(layer.thickness,9))).collect::<Vec<_>>();
    paper_pages(paper,cut,&label,&transform,options,Legend::Section(legend),primitives,dimensions,None)
}

/// @brief 피복 범위에서 절삭과 사각 개구에 해당하는 실제 X 구간을 제거한다.
fn surface_spans(surface: &Value, outline: &[Edge], mechanical: &mechanical::Mechanical<'_>, y: f64) -> Result<Vec<Point>>
{
    let boundary = if surface["rectangle_mm"].is_null()
    {
        outline.to_vec()
    }
    else
    {
        let [x,y,width,height] = serde_json::from_value::<[f64;4]>(surface["rectangle_mm"].clone())?;
        edges::polygon(&[[x,y],[x+width,y],[x+width,y+height],[x,y+height]])
    };
    let material = mechanical.apply_surface(vec![boundary],&surface["id"])?;
    let mut spans = intervals(material.iter().map(Vec::as_slice),y)?;
    for opening in rows(&surface["openings_mm"])?
    {
        let [x,near,width,height] = serde_json::from_value::<[f64;4]>(opening.clone())?;
        if (near..=near+height).contains(&y)
        {
            spans = subtract_interval(spans,[x,x+width]);
        }
    }
    Ok(spans)
}

fn subtract_interval(spans: Vec<Point>, [left,right]: Point) -> Vec<Point>
{
    spans.into_iter().flat_map(|[a,b]| [[a,b.min(left)],[a.max(right),b]])
        .filter(|[a,b]| b-a > SPAN_EPSILON_MM).collect()
}

fn rectangle([left,right]: Point, [lower,upper]: Point, source: &Value, identity: &Value, net: &Value,
    fill: [u8;3], name: &str, transform: &SheetTransform) -> Value
{
    let vertices = [[left,lower],[right,lower],[right,upper],[left,upper]];
    let edges = std::array::from_fn::<_,4,_>(|index| Edge::Line {start:vertices[index],end:vertices[(index+1)%4]});
    path(&[&edges],source,identity,net,Some(fill),name,transform)
}

/// @brief 닫힌 경계와 단면선의 교점에서 짝홀수 규칙으로 채워진 X 구간을 구한다.
fn intervals<'a>(loops: impl IntoIterator<Item=&'a [Edge]>, y: f64) -> Result<Vec<Point>>
{
    let mut x = loops.into_iter().flatten().flat_map(|edge| edge.horizontal_crossings(y)).collect::<Vec<_>>();
    x.sort_by(f64::total_cmp);
    if !x.len().is_multiple_of(2)
    {
        return Err(Error::Geometry("닫힌 도체 경계의 실제 단면 교점이 짝을 이루지 않습니다."));
    }
    Ok(x.chunks_exact(2).filter(|span| span[1]-span[0] > SPAN_EPSILON_MM).map(|span| [span[0],span[1]]).collect())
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

    /// @brief 피복 개구가 기존 절삭과 겹치는 경우 남은 재료만 이어서 표시한다.
    #[test]
    fn opening_intersects_two_existing_surface_spans()
    {
        assert_eq!(subtract_interval(vec![[0.0,2.0],[3.0,8.0],[10.0,11.0]],[1.0,5.0]),[[0.0,1.0],[5.0,8.0],[10.0,11.0]]);
    }
}
