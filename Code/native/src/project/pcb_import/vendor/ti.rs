//! @brief 승인된 TI SPL의 인치 단위와 개구 매크로를 실제 상부 동박으로 복원한다.

use super::super::manufacturing::{Point,number};
use super::super::manufacturing::regions::bounds;
use super::geometry::Copper;
use super::gerber::{self,CHORD_MM,MACRO_MARKER,Macros,OVERLAY_GRID_MM};
use super::{Error,Result,loss};
use geo::Polygon;
use serde_json::{Value,json};

const INCH_MM: f64 = 25.4;
const DIPOLE_BOUNDARY_START: Point = [60.26912,68.9102];
const BAD_MACRO: Error = Error::Unsupported("검토한 TI aperture macro의 문법 범위를 벗어났습니다.");

/// @brief 원래 매크로와 규격 개구를 공용 Gerber 판독기에 연결하고 실제 하단 기준점을 반환한다.
pub(super) fn read<'a>(raw: &[u8], member: &'a str, losses: &mut Vec<Value>) -> Result<(Vec<Copper<'a>>,Point)>
{
    let (normalized,macros) = normalize(raw)?;
    let mut shapes = gerber::effective(&normalized,&macros)?;
    if member == "CC25xx_Folded_Dipole.spl"
    {
        align_dipole_boundary(shapes.first_mut().ok_or(BAD_MACRO)?)?;
    }
    let origin = shapes.iter().map(bounds).fold([f64::INFINITY;2],|start,rect| {
        [start[0].min(rect[0]),start[1].min(rect[1])]
    });
    let copper = shapes.into_iter().map(|shape| Copper {layer:"Top",side:"top",label:"상부 동박",path:member,shape}).collect();
    losses.push(loss("vendor_ti_independent_artwork","SPL에 포함된 독립 상부 패턴만 적용합니다. 회로의 급전, 접지, 나머지 보드·층은 별도입니다."));
    let mut geometry = loss("vendor_gerber_area","Gerber region과 aperture를 동박 면적으로 결합합니다. 원형 aperture 경계는 최대 현 오차 0.002 mm로 표현합니다.");
    geometry["chord_error_mm"] = json!(CHORD_MM);
    geometry["overlay_grid_mm"] = json!(OVERLAY_GRID_MM);
    geometry["source_unit"] = json!("inch");
    geometry["macro_apertures"] = json!(!macros.is_empty());
    losses.push(geometry);
    Ok((copper,origin))
}

/// @brief 접힌 다이폴의 원래 분할 ID를 유지하도록 공개 RC10이 사용한 원문 정점부터 경계를 순회한다.
fn align_dipole_boundary(shape: &mut Polygon<f64>) -> Result<()>
{
    let [x,y] = DIPOLE_BOUNDARY_START;
    let points = &shape.exterior().0;
    let index = points[..points.len()-1].iter().position(|point| (point.x-x).hypot(point.y-y) < OVERLAY_GRID_MM/2.0)
        .ok_or(Error::Geometry("TI 다이폴의 원래 동박 분할 기준 정점을 찾을 수 없습니다."))?;
    shape.exterior_mut(|ring| {
        ring.0.pop();
        ring.0.rotate_left(index);
    });
    Ok(())
}

/// @brief 원래 G70과 USER 개구 선언을 공용 Gerber 입력으로 변환하고 실제 도형은 분리한다.
fn normalize(raw: &[u8]) -> Result<(String,Macros<'_>)>
{
    let source = std::str::from_utf8(raw).ok().filter(|value| value.is_ascii() && !value.contains("%MO"))
        .and_then(|value| value.strip_prefix("G70*"))
        .ok_or(Error::Schema("TI 공급사 원문의 inch 선언이 유효하지 않습니다."))?;
    let mut output = String::from("%MOIN*%\nG01*\n");
    let mut macros = Macros::new();
    let mut sections = source.split('%');
    while let Some(plain) = sections.next()
    {
        output.push_str(plain);
        let Some(extension) = sections.next() else
        {
            break;
        };
        let block = extension.trim();
        if let Some((name,body)) = block.strip_prefix("AM").and_then(|value| value.split_once('*'))
        {
            if !macro_name(name) || macros.insert(name,decode_macro(body)?).is_some()
            {
                return Err(BAD_MACRO);
            }
        }
        else if let Some((aperture,number)) = block.strip_prefix("ADD").and_then(|value| value.strip_suffix('*'))
            .and_then(|value| value.split_once("USER"))
        {
            let name = &block[3+aperture.len()..block.len()-1];
            if !digits(aperture) || !digits(number) || !macros.contains_key(name)
            {
                return Err(Error::Schema("TI aperture가 아직 정의되지 않은 macro를 가리킵니다."));
            }
            output.push_str(&format!("%TA{MACRO_MARKER},{name}*%%ADD{aperture}C,0*%%TD{MACRO_MARKER}*%"));
        }
        else
        {
            output.push('%');
            output.push_str(extension);
            output.push('%');
        }
    }
    if source.bytes().filter(|byte| *byte == b'%').count()%2 != 0
    {
        return Err(Error::Schema("TI SPL의 개구 선언 종료를 확인하십시오."));
    }
    Ok((output,macros))
}

/// @brief 노광을 더하는 닫힌 4점 외곽 및 원형 원시 도형만 실제 mm 경계로 읽는다.
fn decode_macro(body: &str) -> Result<Vec<Polygon<f64>>>
{
    let mut primitives = Vec::new();
    for row in body.split('*').map(str::trim).filter(|row| !row.is_empty())
    {
        let mut fields = row.split(',').map(str::trim);
        let kind = fields.next();
        if fields.next() != Some("1")
        {
            return Err(BAD_MACRO);
        }
        let values = fields.map(|value| number(Some(value),1.0).ok_or(BAD_MACRO)).collect::<Result<Vec<_>>>()?;
        match (kind,values.as_slice())
        {
            (Some("4"),[4.0,coords @ ..,0.0]) if coords.len() == 10 =>
            {
                let points: Vec<_> = coords.chunks_exact(2).map(|pair| [pair[0]*INCH_MM,pair[1]*INCH_MM]).collect();
                if points.first() != points.last()
                {
                    return Err(Error::Geometry("TI aperture macro의 outline이 유효하지 않습니다."));
                }
                primitives.push(gerber::valid_polygon(vec![points])?);
            }
            (Some("1"),[diameter,x,y]) if *diameter > 0.0 =>
                primitives.push(gerber::circle([x*INCH_MM,y*INCH_MM],*diameter*INCH_MM/2.0)?),
            _ => return Err(BAD_MACRO),
        }
    }
    if primitives.is_empty()
    {
        return Err(Error::Schema("TI aperture macro가 비어 있습니다."));
    }
    gerber::unite(&primitives)
}

fn macro_name(value: &str) -> bool
{
    value.strip_prefix("USER").is_some_and(digits)
}

fn digits(value: &str) -> bool
{
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}
