//! @brief 기본 적층의 실제 외면과 목적별 포함 상태에서 물리 표면층을 투영한다.

use super::{CadPurpose, Error, Result, Value, json, required_length};

const KEY: &str = "rfad.physical_setup";
const PROFILE: &str = "rfad.physical-setup/0.1";
const KINDS: [&str; 8] = ["solder_mask","coverlay","adhesive","bondply","finish","ferrite","plating","coating"];

/// @brief 출력 범위에서 빠진 원본의 ID와 사유를 검토와 부속 파일에 남긴다.
pub(super) fn project(document: &Value, layers: &[Value], purpose: CadPurpose) -> Result<(Vec<Value>,Vec<Value>)>
{
    let Some(setup) = document["extensions"].get(KEY) else
    {
        return Ok((Vec::new(),Vec::new()));
    };
    if setup["schema"] != PROFILE
    {
        return Err(Error::Version("지원하지 않는 물리 표면층 원본 버전입니다."));
    }
    let rows = setup["surfaces"].as_array().filter(|rows| rows.len() <= 16)
        .ok_or(Error::Resource("물리 표면층 목록의 상한을 초과했습니다."))?;
    let mut surfaces = Vec::new();
    let mut omitted = Vec::new();
    let flag = if purpose == CadPurpose::Geometry {"visible"} else {"include_in_export"};
    for row in rows
    {
        if excluded(row,flag,&mut omitted)?
        {
            continue;
        }
        let thickness = positive(document,&row["thickness"])?;
        let offset = required_length(document,&row["offset"])?;
        if offset < 0.0
        {
            return Err(Error::Geometry("표면층의 외면 간격은 음수일 수 없습니다."));
        }
        let first = layers.first().ok_or(Error::Geometry("표면층을 놓을 기본 적층이 필요합니다."))?;
        let last = layers.last().expect("기본 적층의 마지막 층이 필요합니다.");
        let z = match row["side"].as_str()
        {
            Some("top") => projected(last,"z_min_mm")? + projected(last,"thickness_mm")? + offset,
            Some("bottom") => projected(first,"z_min_mm")? - offset - thickness,
            _ => return Err(Error::Schema("표면층의 기판 면은 위 또는 아래여야 합니다.")),
        };
        if z.abs() > 1e6 || (z+thickness).abs() > 1e6 || z+thickness <= z
        {
            return Err(Error::Geometry("표면층 위치 또는 두께가 CAD 범위를 벗어났습니다."));
        }
        if row["kind"].as_str().is_none_or(|kind| !KINDS.contains(&kind))
        {
            return Err(Error::Unsupported("기판 표면의 명시 피복층을 지원합니다."));
        }
        let rectangle = match row["coverage"].as_str()
        {
            Some("board") => None,
            Some("rectangle") => Some(rect(document,row)?),
            _ => return Err(Error::Unsupported("전체 기판 피복과 사각 피복을 지원합니다.")),
        };
        let openings = row["openings"].as_array().filter(|rows| rows.len() <= 8)
            .ok_or(Error::Resource("물리 표면층의 사각 개구는 최대 여덟 개입니다."))?;
        let openings = openings.iter().map(|opening| rect(document,opening)).collect::<Result<Vec<_>>>()?;
        surfaces.push(json!({"id":row["id"],"kind":row["kind"],"material_id":row["material_id"],
            "z_min_mm":z,"thickness_mm":thickness,"rectangle_mm":rectangle,"openings_mm":openings}));
    }
    let active = &setup["active_scenario_id"];
    if !active.is_null()
    {
        let parts = setup["parts"].as_array().ok_or(Error::Schema("외부 물체 목록이 필요합니다."))?;
        for part in parts.iter().filter(|part| part["scenario_id"] == *active)
        {
            if !excluded(part,flag,&mut omitted)?
            {
                return Err(Error::Unsupported("현재 기판 CAD 투영에서 활성 시나리오의 외부 물체를 지원하지 않습니다."));
            }
        }
    }
    Ok((surfaces,omitted))
}

/// @brief 관통 가공이 참조한 표면 ID를 원본과 대조하고 선택 여부는 출력 투영에 맡긴다.
pub(super) fn cut_targets<'a>(document: &Value, cut_ids: &'a Value) -> Result<&'a [Value]>
{
    let ids = cut_ids.as_array().ok_or(Error::Schema("가공과 연결할 표면층 ID 목록이 필요합니다."))?;
    let rows = document["extensions"][KEY]["surfaces"].as_array();
    let mut seen = std::collections::BTreeSet::new();
    for id in ids
    {
        let identity = id.as_str().ok_or(Error::Schema("표면층 ID가 필요합니다."))?;
        if !seen.insert(identity) || rows.is_none_or(|surfaces| !surfaces.iter().any(|item| item["id"] == *id))
        {
            return Err(Error::Schema("가공의 표면층 대응이 중복되거나 원본에 없습니다."));
        }
    }
    Ok(ids)
}

fn excluded(row: &Value, flag: &str, omissions: &mut Vec<Value>) -> Result<bool>
{
    let used = row[flag].as_bool().ok_or(Error::Schema("물리 객체의 목적별 포함 상태가 필요합니다."))?;
    if !used
    {
        omissions.push(json!({"id":row["id"],"reason":format!("{flag}=false")}));
    }
    Ok(!used)
}

fn projected(layer: &Value, field: &str) -> Result<f64>
{
    layer[field].as_f64().ok_or(Error::Geometry("기본 적층의 실제 위치와 두께가 필요합니다."))
}

fn positive(document: &Value, length: &Value) -> Result<f64>
{
    let value = required_length(document,length)?;
    if value < 1e-5
    {
        return Err(Error::Geometry("물리 표면층의 길이 또는 두께가 최소 형상 치수보다 작습니다."));
    }
    Ok(value)
}

fn rect(document: &Value, data: &Value) -> Result<[f64;4]>
{
    Ok([required_length(document,&data["x"])?,required_length(document,&data["y"])?,
        positive(document,&data["width"])?,positive(document,&data["height"])?])
}
