//! @brief 지원하는 카드에서 사용자가 명시한 물리 접면의 단일 급전만 생성한다.

use super::{Draft, IFA, Issue, fields, geometry, input, rows};
use crate::project::design_validation::scalar;
use serde_json::{Value, json};
use uuid::Uuid;

const GAP: &str = "port.excitation_box";
const GEOMETRY: &str = "port.reference_geometry_id";
const CONTACT_TOLERANCE: f64 = 1e-11;

fn point(value: &Value, field: &str) -> Draft<[f64; 3]>
{
    let coordinates = value.as_array().filter(|row| row.len() == 3)
        .ok_or_else(|| Issue::at("E_SCHEMA","급전 끝점에는 길이 수량 3개가 필요합니다.",field))?;
    let mut point = [0.0;3];
    for (index,value) in coordinates.iter().enumerate()
    {
        point[index] = input::literal(value,"length",&format!("{field}[{index}]"))?;
    }
    Ok(point)
}

fn known(document: &Value, value: &Value, dimension: &str, missing: &str) -> Draft<f64>
{
    scalar(document,value,dimension)?.ok_or_else(|| Issue::at("E_PORT",missing,GEOMETRY))
}

fn xy(document: &Value, raw: &Value) -> Draft<[f64; 2]>
{
    let read = |value| known(document,value,"length","포트가 연결될 도체 치수가 미정입니다.");
    Ok([read(&raw[0])?,read(&raw[1])?])
}

fn loop_contains(document: &Value, boundary: &Value, p: [f64; 2]) -> Draft<bool>
{
    let points: Vec<_> = rows(boundary).iter().map(|point| xy(document,point)).collect::<Draft<_>>()?;
    let mut inside = false;
    if points.len() < 3
    {
        return Err(Issue::at("E_GEOMETRY","다각형 경계의 꼭짓점이 필요합니다.",GEOMETRY));
    }
    let coord_span = |axis: usize| {
        let (low,high) = points.iter().map(|point| point[axis]).fold((f64::INFINITY,f64::NEG_INFINITY),
            |(low,high),value| (low.min(value),high.max(value)));
        high-low
    };
    let span = coord_span(0).max(coord_span(1));
    let tolerance = 1e-15_f64.max(span*1e-12);
    for (a,b) in points.iter().zip(points.iter().cycle().skip(1))
    {
        let [dx,dy] = [b[0]-a[0],b[1]-a[1]];
        let crosses = (dx*(p[1]-a[1])-dy*(p[0]-a[0])).abs() <= tolerance*dx.hypot(dy);
        if crosses && (0..2).all(|i| (a[i].min(b[i])-tolerance..=a[i].max(b[i])+tolerance).contains(&p[i]))
        {
            return Ok(true);
        }
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0]+(p[1]-a[1])*dx/dy
        {
            inside = !inside;
        }
    }
    Ok(inside)
}

fn contains(document: &Value, shape: &Value, p: [f64; 2], boundary: bool) -> Draft<bool>
{
    match shape["kind"].as_str()
    {
        Some("planar_region") =>
        {
            if !loop_contains(document,&shape["outer"],p)?
            {
                return Ok(false);
            }
            for hole in rows(&shape["holes"])
            {
                if loop_contains(document,hole,p)?
                {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        Some("line_path") =>
        {
            let (a,b) = (xy(document,&shape["start"])?,xy(document,&shape["end"])?);
            let [dx,dy] = [b[0]-a[0],b[1]-a[1]];
            let denominator = dx*dx+dy*dy;
            if denominator <= 0.0
            {
                return Err(Issue::at("E_GEOMETRY","포트가 연결될 도체의 길이가 필요합니다.",GEOMETRY));
            }
            let fraction = (((p[0]-a[0])*dx+(p[1]-a[1])*dy)/denominator).clamp(0.0,1.0);
            let distance = (p[0]-a[0]-fraction*dx).hypot(p[1]-a[1]-fraction*dy);
            let radius = known(document,&shape["width"],"length","포트가 연결될 도체 치수가 미정입니다.")?/2.0;
            Ok(if boundary {(distance-radius).abs() <= 1e-9} else {distance <= radius+1e-12})
        }
        Some("pad") =>
        {
            let [x,y] = xy(document,&shape["center"])?;
            let [w,h] = xy(document,&shape["size"])?;
            let angle = known(document,&shape["rotation"],"angle","포트 패드의 회전각이 미정입니다.")?;
            let (sin,cos) = angle.sin_cos();
            let [dx,dy] = [p[0]-x,p[1]-y];
            let [a,b] = [dx*cos+dy*sin,-dx*sin+dy*cos];
            if shape["pad_shape"] == "circle"
            {
                return Ok((2.0*a/w).powi(2)+(2.0*b/h).powi(2) <= 1.0+1e-12);
            }
            Ok(a.abs() <= w/2.0+1e-12 && b.abs() <= h/2.0+1e-12)
        }
        _ => Err(Issue::at("E_UNSUPPORTED","첫 템플릿 포트의 기준 도체는 면/선/패드여야 합니다.",GEOMETRY)),
    }
}

fn close(a: f64, b: f64) -> bool
{
    (a-b).abs() <= CONTACT_TOLERANCE.max(1e-9*a.abs().max(b.abs()))
}

fn surface(document: &Value, binding: &Value) -> Draft<f64>
{
    let stack = rows(&document["stackup"]);
    let conductor = stack.iter().find(|layer| layer["id"] == binding["layer_id"])
        .ok_or_else(|| Issue::at("E_CONFLICT","기존 도체 층을 선택하십시오.","binding.layer_id"))?;
    let interval = |layer: &Value| -> Draft<(f64,f64)> {
        let z = scalar(document,&layer["z_min"],"length")?;
        let thickness = scalar(document,&layer["thickness"],"length")?;
        z.zip(thickness).ok_or_else(|| Issue::at("E_PORT","명시 포트에는 인접 적층의 높이/두께가 필요합니다.",GAP))
    };
    let (z,thickness) = interval(conductor)?;
    let mut contact = Vec::new();
    for dielectric in stack.iter().filter(|layer| layer["role"] == "dielectric")
    {
        let (lower,depth) = interval(dielectric)?;
        if close(z,lower+depth)
        {
            contact.push(z);
        }
        if close(z+thickness,lower)
        {
            contact.push(lower);
        }
    }
    let [contact] = contact.as_slice() else
    {
        return Err(Issue::at("E_UNSUPPORTED","외측 동박이 한 유전체 경계와 접하는 sheet 모델만 지원합니다.",GAP));
    };
    Ok(*contact)
}

/// @brief 저항·대역·방향·적층 및 실제 두 도체 접점을 확인 후 지정 포트를 추가한다.
pub(super) fn generate(document: &Value, instance: Uuid, binding: &Value, card: &Value,
    recipe: &Value, additions: &mut Value) -> Draft<()>
{
    if recipe.is_null()
    {
        return Ok(());
    }
    if card["schema"] != "rfad.template-card/0.1"
    {
        return Err(Issue::at("E_UNSUPPORTED","문헌 부분 기하 카드는 port:null만 지원합니다. 급전은 생성 후 별도로 검토하십시오.","port"));
    }
    fields(recipe,&["reference_geometry_id","resistance","reference_plane","polarity","direction","validity_hz","excitation_box"],"port")?;
    if !rows(&document["ports"]).is_empty()
    {
        return Err(Issue::at("E_UNSUPPORTED","첫 템플릿 급전은 기존 포트가 없는 단일 포트 프로젝트만 지원합니다.","ports"));
    }
    let vectors = rows(&recipe["direction"]);
    let direction = vectors.iter().map(Value::as_f64).collect::<Option<Vec<_>>>();
    let axis = match (recipe["polarity"].as_i64(),direction.as_deref())
    {
        (Some(1),Some([1.0,0.0,0.0])) => 0,
        (Some(1),Some([0.0,1.0,0.0])) => 1,
        _ => return Err(Issue::at("E_PORT","첫 템플릿 급전은 +x 또는 +y의 명시적 단일 gap을 지원합니다.","port.direction")),
    };
    input::text(&recipe["reference_plane"],"port.reference_plane")?;
    if input::literal(&recipe["resistance"],"impedance","port.resistance")? <= 0.0
    {
        return Err(Issue::at("E_PORT","물리 포트 저항을 양수로 지정하십시오.","port.resistance"));
    }
    fields(&recipe["validity_hz"],&["min","max"],"port.validity_hz")?;
    let low = input::literal(&recipe["validity_hz"]["min"],"frequency","port.validity_hz.min")?;
    let high = input::literal(&recipe["validity_hz"]["max"],"frequency","port.validity_hz.max")?;
    if low <= 0.0 || high <= low
    {
        return Err(Issue::at("E_PORT","물리 포트의 양수 유효 대역이 필요합니다.","port.validity_hz"));
    }
    let box_ = &recipe["excitation_box"];
    fields(box_,&["start","stop"],GAP)?;
    let start = point(&box_["start"],"port.excitation_box.start")?;
    let stop = point(&box_["stop"],"port.excitation_box.stop")?;
    if stop[axis] <= start[axis] || (0..3).any(|index| index != axis && start[index] != stop[index])
    {
        return Err(Issue::at("E_PORT","급전 방향의 양의 1차원 gap이 필요합니다.",GAP));
    }
    let (reference,positive) = if card["template_id"] == IFA
    {
        if !recipe["reference_geometry_id"].is_null()
        {
            return Err(Issue::at("E_PORT","IFA recipe는 생성된 ground를 사용하므로 reference_geometry_id는 null이어야 합니다.",GEOMETRY));
        }
        (json!(geometry::object_id(instance,"ground")),geometry::object_id(instance,"pad"))
    }
    else
    {
        (recipe["reference_geometry_id"].clone(),geometry::object_id(instance,"feed"))
    };
    let generated = rows(&additions["geometry"]);
    let reference_shape = rows(&document["geometry"]).iter().chain(generated)
        .find(|row| row["id"] == reference && row["role"] == "ground")
        .ok_or_else(|| Issue::at("E_PORT","원호 급전에 연결할 기존 ground를 명시하십시오.",GEOMETRY))?;
    let positive_shape = generated.iter().find(|row| row["id"] == positive)
        .ok_or_else(|| Issue::at("E_PORT","생성한 급전 도체가 없습니다.",GEOMETRY))?;
    if reference_shape["layer_id"] != binding["layer_id"]
    {
        return Err(Issue::at("E_UNSUPPORTED","첫 템플릿 급전은 같은 도체 층의 gap만 지원합니다.",GEOMETRY));
    }
    if !close(start[2],surface(document,binding)?)
    {
        return Err(Issue::at("E_PORT","도체/유전체 접면과 명시 급전 높이가 같아야 합니다.",GAP));
    }
    let mut probe = document.clone();
    let parameters = probe["parameters"].as_object_mut().ok_or_else(|| Issue::plain("E_SCHEMA","매개변수 사전이 필요합니다."))?;
    parameters.extend(additions["parameters"].as_object().expect("생성 매개변수 사전이 필요합니다.").clone());
    let (start,stop) = ([start[0],start[1]],[stop[0],stop[1]]);
    if !contains(&probe,reference_shape,start,true)? || !contains(&probe,positive_shape,stop,true)?
    {
        return Err(Issue::at("E_PORT","급전 gap의 시작/끝이 기준 도체와 생성 급전 도체에 연결되지 않습니다.",GAP));
    }
    if contains(&probe,positive_shape,start,false)? || contains(&probe,reference_shape,stop,false)?
    {
        return Err(Issue::at("E_PORT","급전 gap이 두 도체에 동시에 닿습니다.",GAP));
    }
    let port = geometry::object_id(instance,"port");
    if geometry::existing_ids(document).contains(port.as_str())
    {
        return Err(Issue::plain("E_CONFLICT","생성할 포트 UUID가 기존 객체와 충돌합니다."));
    }
    let name = geometry::allocate_name("급전",rows(&document["ports"]).iter().filter_map(|row| row["name"].as_str()))?;
    let mut generated = recipe.clone();
    generated["id"] = json!(port);
    generated["name"] = json!(name);
    generated["kind"] = json!("lumped");
    generated["positive_geometry_id"] = json!(positive);
    generated["reference_geometry_id"] = reference;
    additions["ports"] = json!([generated]);
    Ok(())
}
