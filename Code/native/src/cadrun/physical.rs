//! @brief 기본 적층 외면, 물리 표면층과 활성 설치 시나리오의 CAD 입력을 구성한다.

use super::{CadPurpose, Error, Result, Value, degrees, json, required_length, step_input};
use crate::physical_setup::{KEY, PROFILE, placement::check_offsets, replacements::required_sources};

const KINDS: [&str; 8] = ["solder_mask","coverlay","adhesive","bondply","finish","ferrite","plating","coating"];

#[derive(Default)]
pub(super) struct Physical
{
    pub surfaces: Vec<Value>,
    pub parts: Vec<Value>,
    pub omitted: Vec<Value>,
}

/// @brief 출력 범위에서 빠진 원본의 ID와 사유를 검토와 부속 파일에 남긴다.
pub(super) fn project(document: &Value, layers: &[Value], purpose: CadPurpose) -> Result<Physical>
{
    let Some(setup) = setup(document)? else
    {
        return Ok(Physical::default());
    };
    let mut physical = Physical::default();
    step_input::check_sources(setup)?;
    let flag = if purpose == CadPurpose::Geometry {"visible"} else {"include_in_export"};
    let base = || {
        let first = layers.first().ok_or(Error::Geometry("표면층을 놓을 기본 적층이 필요합니다."))?;
        let last = layers.last().expect("기본 적층의 마지막 층이 필요합니다.");
        Ok([projected(first,"z_min_mm")?,projected(last,"z_min_mm")?+projected(last,"thickness_mm")?])
    };
    physical.surfaces = project_surfaces(document,setup,base,flag,&mut physical.omitted)?;
    let active = &setup["active_scenario_id"];
    if !active.is_null()
    {
        let parts = setup["parts"].as_array().filter(|rows| rows.len() <= 16)
            .ok_or(Error::Resource("설치 시나리오의 외부 물체 목록 상한을 초과했습니다."))?;
        for part in parts.iter().filter(|part| part["scenario_id"] == *active)
        {
            if !excluded(part,flag,&mut physical.omitted)?
            {
                physical.parts.push(project_part(document,part)?);
            }
        }
    }
    Ok(physical)
}

/// @brief 기술 도면이 사용할 물리 표면층의 실제 범위와 개구를 반환한다.
pub(crate) fn drawing_surfaces(document: &Value, base: [f64;2]) -> Result<Vec<Value>>
{
    let Some(setup) = setup(document)? else
    {
        return Ok(Vec::new());
    };
    project_surfaces(document,setup,|| Ok(base),"include_in_export",&mut Vec::new())
}

fn setup(document: &Value) -> Result<Option<&Value>>
{
    let setup = document["extensions"].get(KEY);
    if setup.is_some_and(|setup| setup["schema"] != PROFILE)
    {
        return Err(Error::Version("지원하지 않는 물리 표면층 원본 버전입니다."));
    }
    Ok(setup)
}

fn project_surfaces(document: &Value, setup: &Value, base: impl Fn() -> Result<[f64;2]>, flag: &str,
    omitted: &mut Vec<Value>) -> Result<Vec<Value>>
{
    let rows = setup["surfaces"].as_array().filter(|rows| rows.len() <= 16)
        .ok_or(Error::Resource("물리 표면층 목록의 상한을 초과했습니다."))?;
    let mut surfaces = Vec::new();
    for row in rows
    {
        if excluded(row,flag,omitted)?
        {
            continue;
        }
        let thickness = positive(document,&row["thickness"])?;
        let offset = required_length(document,&row["offset"])?;
        if offset < 0.0
        {
            return Err(Error::Geometry("표면층의 외면 간격은 음수일 수 없습니다."));
        }
        let [bottom,top] = base()?;
        let z = match row["side"].as_str()
        {
            Some("top") => top + offset,
            Some("bottom") => bottom - offset - thickness,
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
    Ok(surfaces)
}

fn project_part(document: &Value, part: &Value) -> Result<Value>
{
    let yaw = degrees(document,&part["yaw"])?;
    if yaw.abs() > 360.0
    {
        return Err(Error::Geometry("외부 물체의 Z축 회전은 -360도에서 360도 사이여야 합니다."));
    }
    let translation: Vec<_> = ["x","y","z"].into_iter().map(|axis| required_length(document,&part[axis])).collect::<Result<_>>()?;
    let mut output = json!({"id":part["id"],"kind":part["kind"],"material_id":part["material_id"],
        "translation_mm":translation,"yaw_deg":yaw});
    if part["kind"] == "step"
    {
        if let Some(replacements) = part.get("instance_replacements")
        {
            let parts = document["extensions"][KEY]["parts"].as_array().map_or(&[][..], Vec::as_slice);
            let donors = required_sources(parts, part)?;
            if !donors.is_empty()
            {
                output["instance_replacements"] = replacements.clone();
                output["replacement_sources"] = json!(donors);
            }
        }
        if let Some(offsets) = part.get("instance_offsets")
        {
            check_offsets(offsets)?;
            output["instance_offsets"] = offsets.clone();
        }
        let raw = step_input::decode(&part["step"])?;
        output["source_step"] = json!({"sha256":part["step"]["sha256"],"bytes":raw.len()});
        return Ok(output);
    }
    if !matches!(part["kind"].as_str(),Some("box" | "isolated_pec_box" | "grounded_pec_box" | "dielectric_case"))
    {
        return Err(Error::Unsupported("현재 외부 배치는 명시 치수의 상자와 하부 개방 케이스를 지원합니다."));
    }
    let size: Vec<_> = ["width","height","depth"].into_iter().map(|axis| positive(document,&part[axis])).collect::<Result<_>>()?;
    if part["kind"] == "dielectric_case"
    {
        let wall = positive(document,&part["case_thickness"])?;
        if size[0].min(size[1]) <= 2.0*wall || size[2] <= wall
        {
            return Err(Error::Geometry("외부 케이스의 벽과 덮개 안에 양의 빈 공간이 필요합니다."));
        }
        output["wall_mm"] = json!(wall);
    }
    output["size_mm"] = json!(size);
    Ok(output)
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
        return Err(Error::Geometry("물리 피복 또는 외부 물체의 길이가 CAD 최소 치수보다 작습니다."));
    }
    Ok(value)
}

fn rect(document: &Value, data: &Value) -> Result<[f64;4]>
{
    Ok([required_length(document,&data["x"])?,required_length(document,&data["y"])?,
        positive(document,&data["width"])?,positive(document,&data["height"])?])
}
