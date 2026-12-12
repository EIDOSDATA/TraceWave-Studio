//! @brief 기존 프로젝트의 물리 구성, 사용자 수량 및 원본 변경 계약이다.

use crate::{Error, Result};
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use uuid::Uuid;

pub(crate) mod conditions;
mod view;
pub(crate) mod placement;
pub(crate) mod replacements;
pub(crate) use view::{em_exclusions, read, stack_review};

pub(crate) const KEY: &str = "rfad.physical_setup";
pub(crate) const PROFILE: &str = "rfad.physical-setup/0.1";
const FLAGS: &[&str] = &["visible", "include_in_em", "include_in_export"];
const SURFACE_LENGTHS: &[&str] = &["offset", "thickness", "x", "y", "width", "height"];
const PART_LENGTHS: &[&str] = &["x", "y", "z", "yaw", "width", "height", "depth"];
const RECTANGLE: &[&str] = &["x", "y", "width", "height"];
const SURFACE_KINDS: &[(&str, &str)] = &[
    ("solder_mask", "솔더마스크"), ("coverlay", "커버레이"), ("adhesive", "접착층"), ("bondply", "본드플라이"),
    ("finish", "표면처리"), ("ferrite", "페라이트"), ("plating", "도금층"), ("coating", "코팅"),
];
const PART_KINDS: &[(&str, &str)] = &[
    ("box", "간이 상자"), ("step", "외부 STEP"), ("dielectric_case", "유전체 케이스 (하부 개방)"),
    ("isolated_pec_box", "비접촉 금속 상자 (PEC)"), ("grounded_pec_box", "급전 기준 패드에 접지한 금속 (PEC)"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section
{
    Stack,
    Surface,
    Scenario,
    Part,
    Activation,
}

impl Section
{
    pub(crate) fn parse(value: &Value) -> Result<Self>
    {
        match value.as_str()
        {
            Some("stack") => Ok(Self::Stack),
            Some("surface") => Ok(Self::Surface),
            Some("scenario") => Ok(Self::Scenario),
            Some("part") => Ok(Self::Part),
            Some("activation") => Ok(Self::Activation),
            _ => Err(Error::Schema("지원하는 물리 구성 구역을 선택하십시오.")),
        }
    }

    pub(crate) fn name(self) -> &'static str
    {
        match self
        {
            Self::Stack => "stack",
            Self::Surface => "surface",
            Self::Scenario => "scenario",
            Self::Part => "part",
            Self::Activation => "activation",
        }
    }

    fn collection(self) -> Option<&'static str>
    {
        match self
        {
            Self::Surface => Some("surfaces"),
            Self::Scenario => Some("scenarios"),
            Self::Part => Some("parts"),
            Self::Stack | Self::Activation => None,
        }
    }

    pub(crate) fn selection(self, value: &Value) -> Result<Option<Uuid>>
    {
        if value.is_null()
        {
            return Ok(None);
        }
        if self.collection().is_none()
        {
            return Err(Error::Schema("단일 물리 설정에는 목록 ID를 지정하지 않습니다."));
        }
        Ok(Some(identity(value)?))
    }

    fn fields(self) -> &'static [&'static str]
    {
        match self
        {
            Self::Stack => &["nominal", "scope"],
            Self::Surface => &["name", "kind", "side", "coverage", "offset", "thickness", "supply_thickness",
                "x", "y", "width", "height", "openings", "material_id", "visible", "include_in_em", "include_in_export"],
            Self::Scenario => &["name"],
            Self::Part => &["name", "scenario_id", "kind", "x", "y", "z", "yaw", "width", "height", "depth", "case_thickness",
                "instance_offsets", "instance_replacements", "material_id", "visible", "include_in_em", "include_in_export"],
            Self::Activation => &["active_scenario_id"],
        }
    }
}

pub(crate) fn identity(value: &Value) -> Result<Uuid>
{
    value.as_str().and_then(|text| Uuid::parse_str(text).ok()).filter(|id| value == &id.to_string())
        .ok_or(Error::Schema("정규 UUID가 필요합니다."))
}

fn text(value: &Value, max: usize) -> Result<&str>
{
    value.as_str().filter(|text| !text.trim().is_empty() && !text.contains('\0') && text.chars().count() <= max)
        .ok_or(Error::Schema("물리 구성의 이름 또는 변경 사유가 유효하지 않습니다."))
}

/// @brief 물리 설정이 없던 과거 개정에도 동일한 비어 있는 조회 형태를 제공한다.
pub(crate) fn model(document: &Value) -> Result<Value>
{
    let Some(setup) = document["extensions"].get(KEY) else
    {
        if document["extensions"].get(conditions::EXTENSION).is_some()
        {
            return Err(Error::Integrity("물리 구성이 없는 개정에 설치 조건이 남아 있습니다."));
        }
        return Ok(json!({"schema":PROFILE,"stack":null,"active_scenario_id":null,"surfaces":[],"scenarios":[],"parts":[]}));
    };
    if setup["schema"] != PROFILE
    {
        return Err(Error::Version("지원하지 않는 물리 구성 원본 버전입니다."));
    }
    for collection in ["surfaces", "scenarios", "parts"]
    {
        rows(setup, collection)?;
    }
    conditions::validate_extension(document, setup)?;
    Ok(setup.clone())
}

fn rows<'a>(setup: &'a Value, collection: &str) -> Result<&'a [Value]>
{
    setup[collection].as_array().filter(|rows| rows.len() <= 16).map(Vec::as_slice)
        .ok_or(Error::Resource("물리 구성 목록의 크기는 16개 이하여야 합니다."))
}

/// @brief 명시 ID로 선택한 원본과 신규 입력용 빈 행을 구분한다.
pub(crate) fn record(setup: &Value, section: Section, id: Option<Uuid>) -> Result<Value>
{
    match section
    {
        Section::Stack => Ok(setup["stack"].clone()),
        Section::Activation => Ok(json!({"active_scenario_id":setup["active_scenario_id"]})),
        section =>
        {
            let Some(id) = id else { return Ok(Value::Null); };
            let collection = section.collection().expect("물리 계층의 목록 이름이 필요합니다.");
            rows(setup, collection)?.iter().find(|row| row["id"] == json!(id)).cloned()
                .ok_or(Error::Conflict("현재 개정에서 지정한 물리 구성 항목을 찾을 수 없습니다."))
        }
    }
}

fn unit(key: &str) -> (&'static str, &'static str)
{
    match key
    {
        "yaw" => ("angle", "deg"),
        _ => ("length", "mm"),
    }
}

fn missing(key: &str) -> Value
{
    let (dimension, unit) = unit(key);
    json!({"value_si":null,"dimension":dimension,"display_unit":unit,"status":"missing","source_refs":[]})
}

fn empty_record(section: Section) -> Value
{
    if section == Section::Stack
    {
        return json!({"nominal":missing("nominal"),"scope":null,"source_refs":[]});
    }
    let mut row = json!({"name":"","source_refs":[]});
    if matches!(section, Section::Surface | Section::Part)
    {
        let dimensions = match section
        {
            Section::Surface => SURFACE_LENGTHS,
            _ => PART_LENGTHS,
        };
        for key in dimensions
        {
            row[*key] = missing(key);
        }
        for key in FLAGS
        {
            row[*key] = json!(*key == "visible");
        }
        row["material_id"] = Value::Null;
        if section == Section::Surface
        {
            row["kind"] = json!("solder_mask");
            row["side"] = json!("top");
            row["coverage"] = json!("board");
            row["openings"] = json!([]);
        }
        else
        {
            row["kind"] = json!("box");
            row["scenario_id"] = Value::Null;
            row["step"] = Value::Null;
        }
    }
    row
}

fn quantity_value(document: &Value, original: &Value, key: &str) -> Result<Option<f64>>
{
    let quantity = match original["parameter_id"].as_str()
    {
        Some(id) => document["parameters"][id].get("quantity").ok_or(Error::Schema("물리 수량이 참조한 매개변수가 없습니다."))?,
        None => original,
    };
    if quantity["dimension"] != unit(key).0
    {
        return Err(Error::Unit("물리 구성의 수량 차원이 필드와 다릅니다."));
    }
    if quantity["value_si"].is_null()
    {
        return Ok(None);
    }
    quantity["value_si"].as_f64().filter(|value| value.is_finite()).map(Some)
        .ok_or(Error::Unit("물리 구성의 수량은 유한한 값이어야 합니다."))
}

fn display_number(value: f64, precision: i32) -> String
{
    let decimal_places = (precision - 1) as usize;
    let scientific = format!("{value:.decimal_places$e}");
    let (mantissa, exponent) = scientific.split_once('e').expect("정규 실수의 지수가 필요합니다.");
    let exponent: i32 = exponent.parse().expect("정규 실수의 십진 지수가 필요합니다.");
    if !(-4..precision).contains(&exponent)
    {
        return format!("{}e{exponent:+03}", trim_number(mantissa));
    }
    let decimals = (precision - 1 - exponent) as usize;
    trim_number(&format!("{value:.decimals$}")).to_owned()
}

fn trim_number(value: &str) -> &str
{
    if value.contains('.')
    {
        return value.trim_end_matches('0').trim_end_matches('.');
    }
    value
}

fn unit_scale(key: &str) -> f64
{
    match key
    {
        "yaw" => std::f64::consts::PI / 180.,
        _ => 0.001,
    }
}

fn display_quantity(document: &Value, original: &Value, key: &str) -> Result<String>
{
    Ok(quantity_value(document, original, key)?.map(|value| display_number(value / unit_scale(key), 15)).unwrap_or_default())
}

fn add_source(original: &Value, reason: &str) -> Result<Value>
{
    let mut refs = original.as_array().cloned().unwrap_or_default();
    if refs.len() >= 128
    {
        return Err(Error::Resource("물리 수량의 출처를 추가할 수 있는 상한에 도달했습니다."));
    }
    refs.push(json!(format!("사용자 변경 사유: {reason}")));
    Ok(json!(refs))
}

fn change_quantity(document: &Value, original: &Value, key: &str, entered: &str, reason: &str) -> Result<Value>
{
    let previous = display_quantity(document, original, key)?;
    if entered == previous
    {
        return Ok(original.clone());
    }
    let mut quantity = missing(key);
    if !entered.trim().is_empty() && entered != "-"
    {
        let value = entered.trim().parse::<f64>().ok().filter(|value| value.is_finite())
            .ok_or(Error::Unit("물리 구성에는 유한한 수량을 입력하십시오."))?;
        let si = value * unit_scale(key);
        if original["value_si"].as_f64() == Some(si)
        {
            return Ok(original.clone());
        }
        quantity["value_si"] = json!(si);
        quantity["status"] = json!("user_entered");
    }
    quantity["source_refs"] = add_source(&original["source_refs"], reason)?;
    Ok(quantity)
}

fn row_options(items: &[Value], initial: Option<&str>) -> Vec<Value>
{
    initial.into_iter().map(|label| json!({"value":"","label":label}))
        .chain(items.iter().map(|item| json!({"value":item["id"],"label":item["name"]}))).collect()
}

fn options(document: &Value, setup: &Value, section: Section, key: &str) -> Option<Vec<Value>>
{
    let predefined: &[(&str, &str)] = match key
    {
        "coverage" => &[("board", "기판 전체"), ("rectangle", "사각 범위")],
        "side" => &[("top", "상면"), ("bottom", "하면")],
        "scope" => &[("", "미정"), ("base", "기본 적층"), ("with_surfaces", "표면층 포함")],
        "kind" if section == Section::Surface => SURFACE_KINDS,
        "kind" => PART_KINDS,
        "material_id" => return Some(row_options(document["materials"].as_array().map_or(&[], Vec::as_slice), Some("미정"))),
        "scenario_id" | "active_scenario_id" =>
        {
            let initial = if key == "scenario_id" {"선택 필요"} else {"기준 PCB"};
            return Some(row_options(setup["scenarios"].as_array().map_or(&[], Vec::as_slice), Some(initial)));
        }
        _ => return None,
    };
    Some(predefined.iter().map(|(value, label)| json!({"value":value,"label":label})).collect())
}

/// @brief 행 삽입·삭제·재정렬 후에도 그대로 남은 개구의 수량과 출처를 우선 보존한다.
fn changed_openings(document: &Value, original: &Value, entered: &str, reason: &str) -> Result<Value>
{
    let mut lines = Vec::new();
    for line in entered.lines().filter(|line| !line.trim().is_empty())
    {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.len() != 4 || lines.len() >= 8
        {
            return Err(Error::Schema("개구는 최대 여덟 줄이며 줄마다 X Y 폭 길이를 mm로 지정합니다."));
        }
        lines.push(fields);
    }
    let previous = original.as_array().map_or(&[][..], Vec::as_slice);
    let mut sources = vec![None; lines.len()];
    let mut used = vec![false; previous.len()];
    for (index, fields) in lines.iter().enumerate()
    {
        let indices = (0..previous.len()).filter(|i| *i == index)
            .chain((0..previous.len()).filter(|i| *i != index));
        for i in indices
        {
            if used[i]
            {
                continue;
            }
            let mut same = true;
            for (key, value) in RECTANGLE.iter().zip(fields)
            {
                let old = display_quantity(document, &previous[i][*key], key)?;
                if *value != old && !(*value == "-" && old.is_empty())
                {
                    same = false;
                    break;
                }
            }
            if same
            {
                sources[index] = Some(i);
                used[i] = true;
                break;
            }
        }
    }
    let mut rectangles = Vec::new();
    for (index, fields) in lines.into_iter().enumerate()
    {
        if let Some(i) = sources[index]
        {
            rectangles.push(previous[i].clone());
            continue;
        }
        let source = previous.get(index).filter(|_| !used[index]);
        let mut rectangle = Map::new();
        for (key, value) in RECTANGLE.iter().zip(fields)
        {
            let old = source.and_then(|row| row.get(*key)).cloned().unwrap_or_else(|| missing(key));
            let changed = if value == "-" && display_quantity(document, &old, key)?.is_empty()
            {
                old
            }
            else
            {
                change_quantity(document, &old, key, value, reason)?
            };
            rectangle.insert((*key).to_owned(), changed);
        }
        rectangles.push(Value::Object(rectangle));
    }
    Ok(json!(rectangles))
}

pub(crate) struct SetupUpdate
{
    pub document: Value,
    pub changed_ids: Vec<Uuid>,
    pub invalidation: Vec<String>,
    pub reason: String,
}

/// @brief 실제 OCCT가 읽은 STEP의 바이트와 경로 검토를 함께 보관한다.
pub(crate) struct ReviewedStep
{
    pub source: Value,
    pub inspection: Value,
}

/// @brief 기존 영수증 조회 뒤 필요한 경우에만 OCCT로 말단 경로를 확인할 수 있는 조건이다.
pub(crate) struct StepAdmission
{
    pub reviewed: Option<ReviewedStep>,
    pub worker: Option<PathBuf>,
    pub busy: bool,
}

/// @brief 실제로 변경한 필드, 출처와 검토 원본을 사용해 단일 개정으로 적용할 값을 만든다.
pub(crate) fn prepare(document: &Value, input: &Value, cad: StepAdmission) -> Result<SetupUpdate>
{
    let section = Section::parse(&input["section"])?;
    let id = section.selection(&input["record_id"])?;
    let reason = text(&input["reason"], 512)?;
    let changes = input["changes"].as_object().ok_or(Error::Schema("물리 구성의 변경 필드가 필요합니다."))?;
    let remove = match input["operation"].as_str()
    {
        Some("remove") if changes.is_empty() && input["step_token"].is_null() && section != Section::Activation => true,
        Some("set") => false,
        _ => return Err(Error::Schema("물리 설정 변경 또는 제거 요청이 유효하지 않습니다.")),
    };
    let mut setup = model(document)?;
    let previous = record(&setup, section, id)?;
    if remove && previous.is_null()
    {
        return Err(Error::Conflict("제거할 물리 구성 원본이 없습니다."));
    }
    let mut updated = Value::Null;
    let mut display_only = false;
    if !remove
    {
        updated = if previous.is_null() {empty_record(section)} else {previous.clone()};
        for (key, value) in changes
        {
            if !section.fields().contains(&key.as_str())
            {
                return Err(Error::Schema("선택한 물리 구성의 편집 필드가 아닙니다."));
            }
            if FLAGS.contains(&key.as_str())
            {
                updated[key] = json!(value.as_bool().ok_or(Error::Schema("포함 상태에는 boolean 값이 필요합니다."))?);
                continue;
            }
            let entered = value.as_str().ok_or(Error::Schema("물리 구성 필드에 편집 문자열이 필요합니다."))?;
            if let Some(choices) = options(document, &setup, section, key)
            {
                if !choices.iter().any(|option| option["value"] == entered)
                {
                    return Err(Error::Schema("물리 구성의 선택 목록에서 값을 지정하십시오."));
                }
                updated[key] = if entered.is_empty() {Value::Null} else {value.clone()};
            }
            else
            {
                if matches!(key.as_str(), "instance_offsets" | "instance_replacements")
                    && entered == view::instance_text(&updated[key], key)
                {
                    continue;
                }
                updated[key] = match key.as_str()
                {
                    "name" => value.clone(),
                    "openings" => changed_openings(document, &updated[key], entered, reason)?,
                    "instance_offsets" => placement::parse_offsets(entered)?,
                    "instance_replacements" => replacements::parse_replacements(entered, &setup)?,
                    key =>
                    {
                        let original = updated.get(key).cloned().unwrap_or_else(|| missing(key));
                        change_quantity(document, &original, key, entered, reason)?
                    }
                };
                if matches!(key.as_str(), "instance_offsets" | "instance_replacements") && updated[key].is_null()
                {
                    updated.as_object_mut().expect("물리 구성 행은 객체입니다.").remove(key);
                }
            }
        }
        apply_part_source(section, &setup, &previous, changes, &mut updated, !input["step_token"].is_null(), &cad)?;
        if section == Section::Surface
        {
            conditional_quantity(&mut updated, changes, "supply_thickness", "bondply", previous["kind"] != "bondply")?;
        }
        if updated == previous
        {
            return Err(Error::Conflict("변경할 물리 구성 항목이 없습니다."));
        }
        if !previous.is_null() && updated["visible"] != previous["visible"]
        {
            let mut baseline = previous.clone();
            baseline["visible"] = updated["visible"].clone();
            display_only = updated == baseline;
        }
        if updated.get("source_refs").is_some()
        {
            updated["source_refs"] = add_source(&updated["source_refs"], reason)?;
        }
    }
    let id = section.collection().map(|_| id.unwrap_or_else(Uuid::new_v4));
    if section.collection().is_some() && !updated.is_null()
    {
        updated["id"] = json!(id);
    }
    replace(&mut setup, section, id, updated)?;
    let mut source = document.clone();
    if remove && section == Section::Scenario
    {
        let scenario = id.ok_or(Error::Schema("제거할 시나리오 ID가 필요합니다."))?;
        conditions::store(&mut source, scenario, None)?;
    }
    validate(&source, &setup)?;
    source["extensions"][KEY] = setup;
    Ok(SetupUpdate {
        document: source,
        changed_ids: id.into_iter().collect(),
        invalidation: invalidation(display_only),
        reason: reason.to_owned(),
    })
}

fn conditional_quantity(row: &mut Value, changes: &Map<String, Value>, key: &str, kind: &str, required: bool) -> Result<()>
{
    if row["kind"] == kind
    {
        if required && row.get(key).is_none()
        {
            row[key] = missing(key);
        }
    }
    else
    {
        if changes.contains_key(key)
        {
            return Err(Error::Schema("선택한 물리 구성 종류에서 사용할 수 없는 두께입니다."));
        }
        row.as_object_mut().expect("물리 구성 행은 객체입니다.").remove(key);
    }
    Ok(())
}

fn apply_part_source(section: Section, setup: &Value, previous: &Value, changes: &Map<String, Value>, row: &mut Value,
    token_used: bool, cad: &StepAdmission) -> Result<()>
{
    if token_used && (section != Section::Part || row["kind"] != "step")
    {
        return Err(Error::Schema("STEP 검토 토큰은 외부 STEP 원본에만 적용합니다."));
    }
    if section != Section::Part
    {
        return Ok(());
    }
    if row["kind"] == "step"
    {
        if token_used
        {
            let source = &cad.reviewed.as_ref().ok_or(Error::Conflict("현재 개정에서 외부 STEP을 다시 미리 보십시오."))?.source;
            if previous["step"]["sha256"] != source["sha256"]
                && ["instance_offsets", "instance_replacements"].into_iter().any(|key| {
                    previous.get(key).is_some() && row.get(key).is_some() && !changes.contains_key(key)
                })
            {
                return Err(Error::Conflict("STEP 원본을 교체하기 전에 이전 말단 참조를 지우십시오."));
            }
            row["step"] = source.clone();
        }
        if row["step"].is_null()
        {
            return Err(Error::Schema("외부 STEP 원본을 먼저 미리 보십시오."));
        }
        if ["instance_offsets", "instance_replacements"].into_iter().any(|key| {
            row.get(key).is_some() && (token_used || row[key] != previous[key])
        })
        {
            check_step_instances(setup, row, cad)?;
        }
    }
    else
    {
        if ["instance_offsets", "instance_replacements"].into_iter().any(|key| changes.contains_key(key) && row.get(key).is_some())
        {
            return Err(Error::Schema("말단 배치와 교체는 외부 STEP 조립에서만 편집할 수 있습니다."));
        }
        row["step"] = Value::Null;
        let fields = row.as_object_mut().expect("외부 물체의 구성은 객체입니다.");
        fields.remove("instance_offsets");
        fields.remove("instance_replacements");
    }
    conditional_quantity(row, changes, "case_thickness", "dielectric_case", true)
}

fn inspect_saved_source(source: &Value, cad: &StepAdmission) -> Result<Value>
{
    use crate::cadrun::{cad_worker_digest, inspect_step, saved_step_bytes};

    let worker = cad.worker.as_deref().ok_or(Error::Unsupported("STEP 말단 원본을 읽을 OCCT 작업자가 필요합니다."))?;
    if cad.busy
    {
        return Err(Error::Resource("다른 CAD 작업이 끝난 뒤 STEP 말단을 편집하십시오."));
    }
    inspect_step(worker, &saved_step_bytes(source)?, &cad_worker_digest(worker)?)
}

fn check_step_instances(setup: &Value, row: &Value, cad: &StepAdmission) -> Result<()>
{
    let reopened;
    let inspection = if let Some(review) = &cad.reviewed
    {
        &review.inspection
    }
    else
    {
        reopened = inspect_saved_source(&row["step"], cad)?;
        &reopened
    };
    if let Some(offsets) = row.get("instance_offsets")
    {
        placement::check_offsets(offsets)?;
        placement::check_inspection(offsets, inspection, &row["instance_replacements"])?;
    }
    if row.get("instance_replacements").is_some()
    {
        replacements::check_inspections(setup, row, inspection, |source| inspect_saved_source(source, cad))?;
    }
    Ok(())
}

fn replace(setup: &mut Value, section: Section, id: Option<Uuid>, record: Value) -> Result<()>
{
    if let Some(collection) = section.collection()
    {
        let mut updated = rows(setup, collection)?.to_vec();
        updated.retain(|row| row["id"] != json!(id));
        if !record.is_null()
        {
            updated.push(record);
            updated.sort_by(|left, right| left["id"].as_str().cmp(&right["id"].as_str()));
        }
        setup[collection] = json!(updated);
    }
    else if section == Section::Activation
    {
        setup["active_scenario_id"] = record["active_scenario_id"].clone();
    }
    else
    {
        setup["stack"] = record;
    }
    Ok(())
}

fn invalidation(display_only: bool) -> Vec<String>
{
    let mut scopes = vec!["revision", "geometry"];
    if !display_only
    {
        scopes.extend(["physics", "network", "metrics", "assessment", "exports"]);
    }
    scopes.into_iter().map(str::to_owned).collect()
}

fn check_quantities(document: &Value, row: &Value, fields: &[&str]) -> Result<()>
{
    for &key in fields
    {
        let value = quantity_value(document, &row[key], key)?;
        let positive = matches!(key, "nominal" | "thickness" | "width" | "height" | "depth" | "case_thickness" | "supply_thickness");
        if value.is_some_and(|number| (positive && number <= 0.) || (key == "offset" && number < 0.))
        {
            return Err(Error::Schema("물리 구성의 길이 또는 두께가 정의역을 벗어났습니다."));
        }
    }
    Ok(())
}

pub(crate) fn validate(document: &Value, setup: &Value) -> Result<()>
{
    conditions::validate_extension(document, setup)?;
    let scenarios = rows(setup, "scenarios")?;
    let parts = rows(setup, "parts")?;
    if !setup["active_scenario_id"].is_null() && !scenarios.iter().any(|row| row["id"] == setup["active_scenario_id"])
    {
        return Err(Error::Schema("활성 설치 시나리오의 원본이 필요합니다."));
    }
    if !setup["stack"].is_null()
    {
        check_quantities(document, &setup["stack"], &["nominal"])?;
    }
    let surfaces = rows(setup, "surfaces")?;
    for feature in [&document["board"]["cutouts"], &document["pcb"]["holes"]].into_iter().flat_map(|list| {
        list.as_array().into_iter().flatten()
    })
    {
        if feature["surface_cut_ids"].as_array().into_iter().flatten().any(|id| !surfaces.iter().any(|row| row["id"] == *id))
        {
            return Err(Error::Schema("가공이 참조하는 표면층을 제거하거나 바꿀 수 없습니다."));
        }
    }
    for section in [Section::Scenario, Section::Surface, Section::Part]
    {
        let collection = section.collection().expect("물리 구성 목록 이름이 필요합니다.");
        for row in rows(setup, collection)?
        {
            text(&row["name"], 128)?;
            if section == Section::Scenario
            {
                conditions::validate_scenario(row)?;
            }
            if section == Section::Part
            {
                if !scenarios.iter().any(|scenario| scenario["id"] == row["scenario_id"])
                {
                    return Err(Error::Schema("외부 물체가 속할 설치 시나리오가 필요합니다."));
                }
                check_quantities(document, row, PART_LENGTHS)?;
                if row["kind"] == "dielectric_case"
                {
                    check_quantities(document, row, &["case_thickness"])?;
                }
                for reference in row["instance_replacements"].as_array().into_iter().flatten()
                {
                    if !parts.iter().any(|donor| donor["id"] != row["id"] && donor["id"] == reference["source_part_id"]
                        && donor["kind"] == "step" && donor["step"]["sha256"] == reference["source_sha256"])
                    {
                        return Err(Error::Conflict("다른 물체가 사용하는 STEP 교체 원본을 변경하거나 제거할 수 없습니다."));
                    }
                }
            }
            if section == Section::Surface
            {
                check_quantities(document, row, SURFACE_LENGTHS)?;
                if row.get("supply_thickness").is_some()
                {
                    check_quantities(document, row, &["supply_thickness"])?;
                }
                for opening in row["openings"].as_array().into_iter().flatten()
                {
                    check_quantities(document, opening, RECTANGLE)?;
                }
            }
        }
    }
    crate::cadrun::validate_saved_step_sources(setup)
}

/// @brief 두 개정에서 물리 구성 또는 설치 조건의 원명령과 역명령을 복원한다.
pub(crate) fn archive_commands(before: &Value, after: &Value, changed: &[Uuid], display_only: bool)
    -> Result<(Value, Value)>
{
    let mut old_setup = model(before)?;
    let new_setup = model(after)?;
    let (section, id) = match changed
    {
        [id] =>
        {
            let section = [Section::Surface, Section::Scenario, Section::Part].into_iter().find(|section| {
                let collection = section.collection().expect("물리 구성 목록 이름이 필요합니다.");
                [&old_setup, &new_setup].into_iter().any(|setup| {
                    setup[collection].as_array().into_iter().flatten().any(|row| row["id"] == json!(id))
                })
            }).ok_or(Error::Integrity("보존할 물리 구성의 변경 대상이 없습니다."))?;
            (section, Some(*id))
        }
        [] if old_setup["stack"] != new_setup["stack"] => (Section::Stack, None),
        [] => (Section::Activation, None),
        _ => return Err(Error::Integrity("한 물리 구성 명령의 변경 ID 수가 다릅니다.")),
    };
    if before["extensions"].get(conditions::EXTENSION) != after["extensions"].get(conditions::EXTENSION)
    {
        let (Section::Scenario, Some(scenario), false) = (section, id, display_only) else
        {
            return Err(Error::Integrity("설치 조건 변경은 시나리오 한 건에만 기록할 수 있습니다."));
        };
        return conditions::archive::commands(before, after, scenario);
    }
    let archived_row = |setup: &Value| -> Result<Value> {
        match record(setup, section, id)
        {
            Err(Error::Conflict(_)) if id.is_some() => Ok(Value::Null),
            result => result,
        }
    };
    let mut previous = archived_row(&old_setup)?;
    let mut updated = archived_row(&new_setup)?;
    replace(&mut old_setup, section, id, updated.clone())?;
    let mut reconstructed = before.clone();
    reconstructed["extensions"][KEY] = old_setup;
    if crate::project::editable_archive_hash(&reconstructed)? != crate::project::editable_archive_hash(after)?
    {
        return Err(Error::Integrity("물리 구성 외의 수정이 보존 개정에 포함됐습니다."));
    }
    if section == Section::Part && !previous.is_null() && !updated.is_null() && previous["step"] == updated["step"]
    {
        previous.as_object_mut().expect("외부 물체의 보존 행은 객체입니다.").remove("step");
        updated.as_object_mut().expect("외부 물체의 보존 행은 객체입니다.").remove("step");
    }
    let command = |record, restore_absence| json!({"type":"physical_setup.edit","payload":{
        "section":section.name(),"record_id":id,"record":record,"display_only":display_only,"restore_absence":restore_absence,
    }});
    Ok((command(updated, false), command(previous, before["extensions"].get(KEY).is_none())))
}

#[cfg(test)]
mod opening_tests
{
    use super::*;

    /// @brief 같은 좌표의 매개변수와 서로 다른 출처가 줄 번호를 따라 이동하지 않도록 한다.
    #[test]
    fn opening_identity_follows_unchanged_rectangle()
    {
        let document = json!({"parameters":{"p":{"quantity":{"dimension":"length","value_si":0.002}}}});
        let mut old = changed_openings(&document, &json!([]), "1 1 2 3\n1 4 2 3", "원본").unwrap();
        old[1]["width"] = json!({"parameter_id":"p","source_refs":["설계 원문"]});
        let retained = changed_openings(&document, &old, "1 4 2 3", "첫 행 삭제").unwrap();
        assert_eq!(retained[0], old[1]);
        let moved = changed_openings(&document, &old, "1 4 2 3\n1 1 2 3", "순서 변경").unwrap();
        assert_eq!(moved, json!([old[1],old[0]]));
        let inserted = changed_openings(&document, &old, "1 1 2 3\n1 5 2 3\n1 4 2 3", "중간 삽입").unwrap();
        assert_eq!(inserted[2], old[1]);
        assert!(inserted[1]["width"].get("parameter_id").is_none());
        assert_eq!(inserted[1]["width"]["source_refs"].as_array().unwrap().len(), 1);
    }
}
