//! @brief ODB++ ZIP의 보존 원문, 실제 matrix와 단일 보드 프로파일을 분석한다.

use super::manufacturing::{Contacts,Point,point};
use super::*;

mod contacts;
mod copper;
mod panel;
mod placements;
mod syntax;
mod zip_input;

use zip_input::Archive;

pub(super) const ODB_FORMAT: &str = "odbpp_zip";
const PROFILE_ONLY: &str = "같은 보드 외곽을 확인한 뒤 직선 내부 절삭을 반영합니다. 층·넷·홀·부품은 원문에 보존합니다.";
const REVIEW_ONLY: &str = "지원하는 단일 보드 직선 프로파일이 없어 원문을 읽기만 합니다.";

/// @brief 실제 컨테이너, 보드 구조와 동박 해석 코드의 출처를 고정한다.
pub(super) fn identity() -> Result<Value>
{
    let source = json!({"entry":sha256(include_bytes!("odb.rs")),"zip":sha256(include_bytes!("odb/zip_input.rs")),
        "panel":sha256(include_bytes!("odb/panel.rs")),"copper":sha256(include_bytes!("odb/copper.rs")),
        "syntax":sha256(include_bytes!("odb/syntax.rs")),"contacts":sha256(include_bytes!("odb/contacts.rs")),
        "placements":sha256(include_bytes!("odb/placements.rs")),
        "geometry":sha256(include_bytes!("manufacturing.rs")),"regions":sha256(include_bytes!("manufacturing/regions.rs")),
        "archive_reader":"zip-4.6.1","polygon_validation":"geo-0.34.0","polygon_union":"i_overlay-9.2.1"});
    Ok(json!({"profile_id":"rfad.native-odbpp-parser/0.1","engine":"rust","entry_sha256":source["entry"],
        "source_sha256":canonical_hash(&source)?}))
}

/// @brief 단일 ZIP 원문의 실제 제조 구조를 출처와 함께 반환한다.
pub(super) fn package(name: &str, raw: &[u8]) -> Result<Value>
{
    if name.rsplit_once('.').is_none_or(|(_,extension)| !extension.eq_ignore_ascii_case("zip"))
    {
        return Err(Error::Unsupported("ODB++ 데이터셋의 ZIP 원문 하나를 선택하십시오."));
    }
    let data = read(raw)?;
    let losses = data["losses"].as_array().into_iter().flatten().map(|loss| {
        let mut loss = loss.clone();
        loss["path"] = json!(name);
        loss
    }).collect::<Vec<_>>();
    Ok(json!({"schema":"rfad.pcb-parse/0.1","format":ODB_FORMAT,"records":[{"path":name,"data":data}],
        "mapping":[],"losses":losses,"raw_preservation_required":true,"manufacturing_verified":false,"physics_verified":false}))
}

fn read(raw: &[u8]) -> Result<Value>
{
    let mut archive = Archive::open(raw)?;
    let matrices: Vec<_> = archive.names().filter(|path| *path == "matrix/matrix" || path.ends_with("/matrix/matrix"))
        .map(str::to_owned).collect();
    let [matrix_name] = matrices.as_slice() else
    {
        return Err(Error::Schema("단일 ODB++ matrix/matrix가 필요합니다."));
    };
    let prefix = matrix_name.strip_suffix("matrix/matrix").expect("등록한 matrix 경로가 필요합니다.");
    let steps_dir = format!("{prefix}steps/");
    let steps: Vec<_> = archive.names().filter_map(|name| {
        name.strip_prefix(&steps_dir)?.strip_suffix("/profile").filter(|step| !step.is_empty() && !step.contains('/'))
    }).map(str::to_owned).collect();
    let matrix = archive.read_text(matrix_name)?;
    let lines: Vec<_> = matrix.lines().map(str::trim).collect();
    let layer_count = lines.iter().filter(|line| **line == "LAYER {").count();
    if steps.is_empty() || layer_count == 0 || !lines.contains(&"STEP {")
    {
        return Err(Error::Schema("ODB++ matrix에서 보드 step과 원문 프로파일을 확인하십시오."));
    }
    let features = archive.names().filter(|path| path.starts_with(&steps_dir) && path.ends_with("/features")).count();
    let steps_with_eda: Vec<_> = steps.iter().filter(|step| archive.has(&format!("{steps_dir}{step}/eda/data"))).collect();
    let info_path = format!("{prefix}misc/info");
    let info = if archive.has(&info_path) {archive.read_text(&info_path)?} else {String::new()};
    let metadata: BTreeMap<_,_> = info.lines().filter_map(|line| line.split_once('=')).collect();
    let version = read_version(&metadata);
    let (panels,panel_exclusions) = panel::inspect(&mut archive,&steps_dir,&steps)?;
    let editable = if let [step] = steps.as_slice() && matches_step(&lines,step)
    {
        let header = format!("{steps_dir}{step}/stephdr");
        let repeats = archive.has(&header) && archive.read_text(&header)?.lines().any(|line| line.trim_start().starts_with("STEP-REPEAT"));
        if repeats
        {
            None
        }
        else
        {
            let text = archive.read_text(&format!("{steps_dir}{step}/profile"))?;
            profile(&text,step)
        }
    }
    else
    {
        None
    };
    let (copper,parts,placements) = if let [step] = steps.as_slice() && editable.is_some()
    {
        let base = format!("{steps_dir}{step}/");
        let eda_path = format!("{base}eda/data");
        let eda = if archive.has(&eda_path) {archive.read_text(&eda_path)?} else {String::new()};
        let definitions = syntax::layers(&matrix);
        let copper = copper::inspect(&mut archive,&base,&definitions,&eda)?;
        let parts = contacts::inspect(&mut archive,&base,&definitions,&eda,&metadata)?;
        let kicad = metadata.get("SAVE_APP").is_some_and(|value| value.starts_with("KiCad EDA "));
        let placements = placements::inspect(&mut archive,&base,&definitions,&eda,kicad,&parts)?;
        (copper,parts,placements)
    }
    else
    {
        (copper::Copper::default(),Contacts::default(),Vec::new())
    };
    let (code,mut message) = if !copper.traces.is_empty()
    {
        ("odbpp_partial_copper",format!("외곽과 절삭을 대조합니다. 층과 넷을 지정하면 EDA 배선 참조가 있는 직선 및 원호 {}개를 반영합니다. 나머지 제조 정보는 원문에 보존합니다.",copper.traces.len()))
    }
    else if editable.is_some()
    {
        ("odbpp_profile_only",PROFILE_ONLY.to_owned())
    }
    else
    {
        ("odbpp_review_only",REVIEW_ONLY.to_owned())
    };
    if !parts.pads.is_empty() || !parts.holes.is_empty() || !parts.stack.is_empty() || !placements.is_empty()
    {
        message.push_str(&format!(" 선택 가능한 원형 및 사각 패드 {}개, 원형 홀 {}개, 적층 {}개, 실장 위치 {}개.",
            parts.pads.len(),parts.holes.len(),parts.stack.len(),placements.len()));
    }
    if !copper.regions.areas.is_empty() || copper.regions.exclusion_count > 0
    {
        message.push_str(&format!(" 적용 가능한 채움 동박 {}개, 제외 {}건.",copper.regions.areas.len(),copper.regions.exclusion_count));
        for reason in &copper.regions.reasons
        {
            message.push(' ');
            message.push_str(reason);
        }
    }
    if !panels.is_empty()
    {
        let arrays: Vec<_> = panels.iter().flat_map(|panel| panel["repeats"].as_array().into_iter().flatten()).collect();
        let instances: u64 = arrays.iter().map(|row| row["count"][0].as_u64().unwrap_or_default()
            *row["count"][1].as_u64().unwrap_or_default()).sum();
        message = format!("원본 보드 step을 참조하는 패널 {}개, 반복 배치 {}개와 보드 {instances}개를 확인했습니다.",panels.len(),arrays.len());
    }
    if !panel_exclusions.is_empty()
    {
        message.push_str(&format!(" 지원하지 않는 패널 구성 {}건은 원문에 보존합니다.",panel_exclusions.len()));
    }
    Ok(json!({"schema":"rfad.odbpp-read/0.1","version":version,"source_sha256":sha256(raw),"steps":steps,
        "steps_with_eda":steps_with_eda,"layer_count":layer_count,"feature_files":features,"panels":panels,"panel_exclusions":panel_exclusions,
        "editable_profile":editable,"editable_traces":copper.traces,"editable_pads":parts.pads,"editable_holes":parts.holes,
        "editable_stack":parts.stack,"editable_components":placements,"editable_regions":copper.regions.areas,"region_exclusions":copper.regions.exclusions,
        "region_exclusion_count":copper.regions.exclusion_count,
        "losses":[{"code":code,"message":message,"raw_preserved":true}]}))
}

fn read_version(fields: &BTreeMap<&str,&str>) -> String
{
    let version = ["ODB_VERSION_MAJOR","ODB_VERSION_MINOR"].map(|key| fields.get(key).map(|value| value.trim()));
    if let [Some(major),Some(minor)] = version && [major,minor].iter().all(|value| {
        (1..=8).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit())
    })
    {
        return format!("{major}.{minor}");
    }
    "unspecified".to_owned()
}

fn matches_step(matrix: &[&str], step: &str) -> bool
{
    let mut blocks = matrix.iter().enumerate().filter(|(_,line)| **line == "STEP {");
    let Some((start,_)) = blocks.next().filter(|_| blocks.next().is_none()) else
    {
        return false;
    };
    let Some(end) = matrix[start+1..].iter().position(|line| *line == "}") else
    {
        return false;
    };
    let mut name = matrix[start+1..start+1+end].iter().filter_map(|line| line.strip_prefix("NAME=").map(str::trim));
    name.next().is_some_and(|item| folded(item) == folded(step)) && name.next().is_none()
}

fn profile(text: &str, step: &str) -> Option<Value>
{
    let mut rows = text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.split_whitespace().collect::<Vec<_>>());
    let declaration = rows.next()?;
    let unit = match declaration.as_slice()
    {
        [value] => value.strip_prefix("UNITS=")?,
        _ => return None,
    };
    let factor = scale(unit)?;
    let mut opening = rows.next()?;
    if opening == ["F","1"]
    {
        opening = rows.next()?;
    }
    if !matches!(opening.as_slice(),["S","P",number] if !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    let mut outer = None;
    let mut holes = Vec::new();
    let mut current: Option<(&str,Vec<Point>)> = None;
    let mut ended = false;
    for row in rows
    {
        if ended
        {
            return None;
        }
        match (row.as_slice(),current.as_mut())
        {
            (["OB",x,y,kind @ ("I" | "H")],None) => current = Some((*kind,vec![point(Some(x),Some(y),factor)?])),
            (["OS",x,y],Some((_,points))) if points.len() < 65 =>
            {
                let next = point(Some(x),Some(y),factor)?;
                if points.last() != Some(&next)
                {
                    points.push(next);
                }
            }
            (["OE"],Some(_)) =>
            {
                let (kind,mut points) = current.take()?;
                if points.len() < 4 || points.pop() != points.first().copied()
                    || points.iter().enumerate().any(|(index,point)| points[..index].contains(point))
                {
                    return None;
                }
                if kind == "I"
                {
                    if outer.replace(points).is_some()
                    {
                        return None;
                    }
                }
                else
                {
                    holes.push(points);
                    if holes.len() > 16
                    {
                        return None;
                    }
                }
            }
            (["SE"],None) => ended = true,
            _ => return None,
        }
    }
    if !ended
    {
        return None;
    }
    Some(json!({"step":step,"units":unit,"outer_mm":outer?,"cutouts_mm":holes}))
}

fn scale(unit: &str) -> Option<f64>
{
    match unit
    {
        "MM" => Some(1.0),
        "INCH" => Some(25.4),
        _ => None,
    }
}

fn folded(name: &str) -> String
{
    name.case_fold().collect()
}
