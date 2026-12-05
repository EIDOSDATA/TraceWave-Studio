//! @brief Qorvo WB003의 원래 세 동박, 외곽, 비아 및 상부 겹침을 읽는다.

use super::super::manufacturing::regions::bounds;
use super::geometry::Copper;
use super::gerber::{self,Macros,OVERLAY_GRID_MM};
use super::{Error,Result,loss,read_member};
use geo::{Area,Polygon};
use serde_json::{Value,json};

struct Artwork
{
    layer: &'static str,
    side: &'static str,
    role: &'static str,
    path: &'static str,
    sha256: &'static str,
}

const COPPER: [Artwork;3] = [
    Artwork {layer:"Top",side:"top",role:"안테나",path:"minihoe_milling_top_antenna.gbr",
        sha256:"c66e6867f686e90dbd6e9cdc1de0b2ce9fc86d5ddadc1fbd57c2b06432978989"},
    Artwork {layer:"Top",side:"top",role:"CPW 접지",path:"minihoe_milling_top_CPW_ground.gbr",
        sha256:"719f6de99b4c811bd73322105a90d1a6fa65cfc2611226213c63c2a49eea0264"},
    Artwork {layer:"Bottom",side:"bottom",role:"하면 접지",path:"minihoe_milling_btm_ground.gbr",
        sha256:"96cd47f59e3949bebb4f98503c3da4aff0128dc0dca9c51cdd51a559a34036ab"},
];
const OUTLINE: (&str,&str) = ("minihoe_outline.gbr","17bd374ca4843f0f550461402c2a72e8ab56d14f1dcbcb35726262f947d7d21e");
const VIA: (&str,&str) = ("minihoe_via_hole.gbr","9c6faba35c80de6fe57083098b884d0267d8e456dbc5c013e90d3763994ca2ec");

#[derive(Default)]
struct Contour<'a>
{
    first: Option<&'a str>,
    last: Option<&'a str>,
}

/// @brief 안테나·접지를 각각 보존하고 도금이나 전기 접촉을 추정하지 않는다.
pub(super) fn read(raw: &[u8], losses: &mut Vec<Value>) -> Result<(Vec<Copper<'static>>,Vec<Value>)>
{
    let mut surfaces = Vec::new();
    let mut members = Vec::new();
    for item in &COPPER
    {
        let (shape,closures) = gerber_member(raw,item.path,item.sha256)?;
        surfaces.push(shape);
        members.push(json!({"path":item.path,"sha256":item.sha256,"role":item.role,"implicit_closures":closures}));
    }
    let (outline,_) = gerber_member(raw,OUTLINE.0,OUTLINE.1)?;
    members.push(json!({"path":OUTLINE.0,"sha256":OUTLINE.1,"role":"기준 외곽","bounds_mm":overall_bounds(&outline)}));
    read_member(raw,VIA.0,VIA.1)?;
    members.push(json!({"path":VIA.0,"sha256":VIA.1,"role":"비아 도면"}));

    losses.push(loss("vendor_qorvo_wb003_outline_drill","안테나와 두 접지 도체를 적용합니다. 외곽과 via 홀 도면은 원문으로 남기며 드릴, 도금, 층간 연결은 생성하지 않습니다."));
    let mut closure = loss("vendor_qorvo_wb003_closure","mm Gerber의 G37에서 열린 직선 윤곽을 시작점까지 닫고 clear 영역을 뺍니다.");
    closure["overlay_grid_mm"] = json!(OVERLAY_GRID_MM);
    closure["source_unit"] = json!("mm");
    losses.push(closure);
    let contact = gerber::intersection(&surfaces[0],&surfaces[1])?;
    if !contact.is_empty()
    {
        let area: f64 = contact.iter().map(Area::unsigned_area).sum();
        let mut overlap = loss("vendor_qorvo_wb003_overlap","WB003 상면의 안테나 스텁과 CPW 접지의 원문 겹침을 유지합니다. 포트·넷이나 층간 연결은 추정하지 않습니다.");
        overlap["overlap_mm2"] = json!((area*1e9).round_ties_even()/1e9);
        overlap["bounds_mm"] = json!(overall_bounds(&contact));
        losses.push(overlap);
    }
    let copper = COPPER.iter().zip(surfaces).flat_map(|(item,shapes)| shapes.into_iter().map(move |shape| {
        Copper {layer:item.layer,side:item.side,label:item.role,path:item.path,shape}
    })).collect();
    Ok((copper,members))
}

fn gerber_member(raw: &[u8], name: &str, digest: &str) -> Result<(Vec<Polygon<f64>>,usize)>
{
    let member = read_member(raw,name,digest)?;
    let (normalized,closures) = normalize(&member)?;
    let shapes = gerber::effective(&normalized,&Macros::new())?;
    Ok((shapes,closures))
}

fn overall_bounds(shapes: &[Polygon<f64>]) -> [f64;4]
{
    shapes.iter().map(bounds).fold([f64::INFINITY,f64::INFINITY,f64::NEG_INFINITY,f64::NEG_INFINITY],|old,new| {
        [old[0].min(new[0]),old[1].min(new[1]),old[2].max(new[2]),old[3].max(new[3])]
    })
}

/// @brief 검토된 WB003 프로파일에서 G37이 생략한 직선만 명시하고 원본 파일은 보존한다.
fn normalize(raw: &[u8]) -> Result<(String,usize)>
{
    let source = std::str::from_utf8(raw).ok().filter(|text| text.is_ascii())
        .ok_or(Error::Schema("WB003 Gerber의 ASCII 제조 원문이 필요합니다."))?;
    let lines: Vec<_> = source.lines().map(str::trim).collect();
    if !["%MOMM*%","G71*","%FSLAX33Y33*%"].iter().all(|value| lines.contains(value))
    {
        return Err(Error::Schema("WB003 Gerber 단위 및 절대좌표 선언이 다릅니다."));
    }
    let mut current: Option<Contour<'_>> = None;
    let mut closed = 0;
    let mut output = String::new();
    for line in lines
    {
        if line.is_empty() || line.starts_with("G04") || matches!(line,"G90*" | "G71*")
        {
            continue;
        }
        if line == "G36*"
        {
            if current.replace(Contour::default()).is_some()
            {
                return Err(Error::Schema("WB003 Gerber 동박 영역이 중첩됐습니다."));
            }
        }
        else if line == "G37*"
        {
            let Contour {first:Some(first),last:Some(last)} = current.take()
                .ok_or(Error::Geometry("WB003 Gerber 영역 시작점과 직선 경계가 필요합니다."))? else
            {
                return Err(Error::Geometry("WB003 Gerber 영역 시작점과 직선 경계가 필요합니다."));
            };
            if first != last
            {
                output.push_str(first);
                output.push_str("D01*\n");
                closed += 1;
            }
        }
        else if let Some(contour) = current.as_mut()
        {
            let Some((anchor,opcode)) = coordinate_command(line) else
            {
                return Err(Error::Unsupported("WB003 Gerber 영역의 유한 직선 문법을 벗어났습니다."));
            };
            if opcode == "02"
            {
                if contour.first.replace(anchor).is_some()
                {
                    return Err(Error::Unsupported("WB003 Gerber 영역은 한 폐곡선만 받습니다."));
                }
            }
            else
            {
                if contour.first.is_none()
                {
                    return Err(Error::Geometry("WB003 Gerber 영역 시작점과 직선 경계가 필요합니다."));
                }
                contour.last = Some(anchor);
            }
        }
        output.push_str(line);
        output.push('\n');
    }
    if current.is_some()
    {
        return Err(Error::Schema("WB003 Gerber 영역의 G37 종료를 확인하십시오."));
    }
    Ok((output,closed))
}

fn coordinate_command(line: &str) -> Option<(&str,&str)>
{
    let body = line.strip_suffix('*')?;
    let (anchor,opcode) = body.split_once('D')?;
    let (x,y) = anchor.strip_prefix("G01X")?.split_once('Y')?;
    let axis = |value: &str| {
        let value = value.strip_prefix('-').unwrap_or(value);
        (1..=6).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit())
    };
    (matches!(opcode,"01" | "02") && axis(x) && axis(y)).then_some((anchor,opcode))
}
