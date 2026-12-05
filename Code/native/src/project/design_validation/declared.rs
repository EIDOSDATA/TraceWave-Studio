//! @brief 명시 제약과 기대 연결 및 제조 검사에서 확인된 위반만 공개 진단으로 조립한다.

use super::{DesignPurpose, id, rows};
use crate::project::drawing::mechanical::Mechanical;
use crate::project::network_import::quantity::unit_scale;
use crate::{Result, canonical_hash, physical_setup};
use geometry::{Board, Footprint, mm};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

mod boundary;
mod connectivity;
mod geometry;
mod layout;

pub(in crate::project) use layout::layout_clearance;
mod manufacturing;

const BOARD_LIMITS: [(&str, &str); 4] = [
    ("board_width_max","기판 X 최대 크기"), ("board_height_max","기판 Y 최대 크기"),
    ("board_diameter_max","원형 기판 최대 지름"), ("board_thickness_max","적층 전체 최대 두께"),
];
const MAX_ISSUES: usize = 128;

/// @brief 규칙을 켠 입력에 한해 개정과 검사 범위를 담은 차단 진단을 생성한다.
pub(super) fn violations(document: &Value, purpose: DesignPurpose, geometries: &[&Value]) -> Result<Vec<Value>>
{
    let declared = !rows(&document["connections"]).is_empty()
        || rows(&document["targets"]).iter().any(|target| target.get("constraints").is_some());
    if !declared && rows(&document["pcb"]["keepouts"]).is_empty()
    {
        return Ok(Vec::new());
    }
    let mut targets: Vec<_> = rows(&document["targets"]).iter().map(id).collect();
    targets.sort_unstable();
    let mut report = Report {document, scope:json!({"inclusion":purpose.inclusions().0,
        "target_ids":targets,"manufacturing_profile_id":null}), issues:Vec::new()};
    let profiles = constraints(document,&mut report)?;
    let board = Board::read(document);
    let cutting = !rows(&document["board"]["cutouts"]).is_empty() || !rows(&document["pcb"]["holes"]).is_empty();
    let mechanical = cutting.then(|| Mechanical::read(document)).transpose();
    let mut shapes = Vec::new();
    let mut unknown = Vec::new();
    if geometries.is_empty()
    {
        report.unevaluated();
    }
    for &row in geometries
    {
        let resolved = mechanical.as_ref().ok()
            .and_then(|mechanical| Footprint::from_geometry(document,row,mechanical.as_ref()));
        let Some(shape) = resolved else
        {
            unknown.push(id(row));
            report.unevaluated();
            continue;
        };
        let clearance = board.as_ref().and_then(|board| board.clearance(&shape));
        report.bound(Check::new("board_containment","",vec![id(row)],vec![format!("geometry.{}",id(row)),"board.outline".into()])
            .location(clearance.map(|(_,p)| p)),
            clearance.map(|(distance,_)| distance),Some(0.0),false,shape.guard,
            json!(["RFAD-D0-3.4/FN-009"]),"mm")?;
        shapes.push(shape);
    }
    let max_clearance = profiles.iter().filter_map(|profile| profile["rules"]["minimum_clearance"]["value_si"].as_f64())
        .filter(|limit| *limit <= 2000.0).map(|limit| limit * 1000.0).fold(0.0,f64::max);
    let mut contacts = connectivity::contacts(document,&shapes,&unknown,max_clearance,&mut report)?;
    let vias = connectivity::vias(document,&shapes,&mut contacts,&mut report)?;
    contacts.expected(document,&mut report)?;
    manufacturing::evaluate(&profiles,board.as_ref(),&shapes,&contacts,&vias,&unknown,&mut report)?;
    manufacturing::keepouts(document,&shapes,&mut report)?;
    Ok(report.issues.into_iter().flatten().filter(|check| declared || check["rule"] == "pcb_keepout").map(|check| {
        json!({"code":"E_DESIGN_CONSTRAINT","severity":"blocking","message_ko":check["message"],
            "entity_ids":check["object_ids"],"field_paths":check["field_paths"],"details":check,
            "suggested_actions":["제약/연결/DRC에서 현재 개정을 다시 검사하십시오."],"recoverable":true})
    }).collect())
}

fn constraints<'a>(document: &'a Value, report: &mut Report<'_>) -> Result<Vec<&'a Value>>
{
    let mut profiles = BTreeSet::new();
    let sizes = board_sizes(document);
    for target in rows(&document["targets"])
    {
        let Some(rules) = target.get("constraints") else
        {
            continue;
        };
        let prefix = format!("targets.{}.constraints",id(target));
        for ((key,label), actual) in BOARD_LIMITS.into_iter().zip(sizes)
        {
            let check = Check::new(key,"",vec![id(target)],vec![format!("{prefix}.{key}")])
                .details(json!({"label":label,"target_revision":target["revision_id"]}));
            report.limit(check,actual,&rules[key],true,"mm",0.0)?;
        }
        for row in rows(&rules["parameter_bounds"])
        {
            let parameter_id = row["parameter_id"].as_str().unwrap_or_default();
            let parameter = &document["parameters"][parameter_id];
            let raw = &parameter["quantity"];
            let dimension = raw["dimension"].as_str().unwrap_or_default();
            let unit = if dimension == "length" {"mm"} else {raw["display_unit"].as_str().unwrap_or_default()};
            let scale = unit_scale(unit,dimension);
            let actual = raw["value_si"].as_f64().zip(scale).map(|(value,scale)| value/scale);
            for (key,rule,maximum) in [("minimum","parameter_minimum",false),("maximum","parameter_maximum",true)]
            {
                let limit = &row[key];
                let mut converted = limit.clone();
                if unit != "mm" && unit != "1"
                {
                    converted["value_si"] = json!(limit["value_si"].as_f64().zip(scale).map(|(value,scale)| value/scale));
                }
                let check = Check::new(rule,"",vec![id(target),parameter_id],
                    vec![format!("{prefix}.parameter_bounds"),format!("parameters.{parameter_id}")]);
                report.limit(check,actual,&converted,maximum,unit,0.0)?;
            }
            if row["integer"] == true
            {
                match actual
                {
                    None => report.unevaluated(),
                    Some(value) if value.fract() != 0.0 =>
                    {
                        report.failed(Check::new("parameter_integer","무차원 정수 제약을 검사합니다.",
                            vec![id(target),parameter_id],vec![format!("parameters.{parameter_id}")])
                            .measured(value).sources(row["source_refs"].clone()).unit("1"))?;
                    }
                    _ => (),
                }
            }
        }
        if let Some(profile) = rules["manufacturing_profile_id"].as_str()
        {
            profiles.insert(profile);
        }
    }
    let known: BTreeMap<_,_> = rows(&document["manufacturing_profiles"]).iter().map(|profile| (id(profile),profile)).collect();
    profiles.into_iter().map(|profile| known.get(profile).copied()
        .ok_or(crate::Error::Conflict("제약이 참조한 제조 규칙이 없습니다."))).collect()
}

fn board_sizes(document: &Value) -> [Option<f64>; 4]
{
    let outline = &document["board"]["outline"];
    let diameter = (outline["kind"] == "circle").then(|| mm(document,&outline["radius"]).map(|radius| 2.0*radius)).flatten();
    let width = diameter.or_else(|| mm(document,&outline["width"]));
    let height = diameter.or_else(|| mm(document,&outline["height"]));
    let layers: Option<Vec<_>> = rows(&document["stackup"]).iter().map(|row| {
        mm(document,&row["z_min"]).zip(mm(document,&row["thickness"]))
    }).collect();
    let thickness = layers.filter(|layers| !layers.is_empty()).and_then(|layers| {
        let setup = physical_setup::model(document).ok()?;
        if !rows(&setup["surfaces"]).is_empty()
        {
            return physical_setup::stack_review(document,&setup).ok()?["full_extent_si"].as_f64();
        }
        let low = layers.iter().map(|(z,_)| *z).fold(f64::INFINITY,f64::min);
        let high = layers.iter().map(|(z,t)| z+t).fold(f64::NEG_INFINITY,f64::max);
        Some(high-low)
    });
    [width,height,diameter,thickness]
}

/// @brief 공개 보고서의 상세 위치, 위반 수치와 원본 출처를 보존한다.
struct Check<'a>
{
    rule: &'a str,
    message: &'a str,
    objects: Vec<&'a str>,
    paths: Vec<String>,
    measured: Option<f64>,
    limit: Option<f64>,
    unit: &'a str,
    sources: Value,
    location: Option<[f64; 2]>,
    details: Value,
}

impl<'a> Check<'a>
{
    fn new(rule: &'a str, message: &'a str, objects: Vec<&'a str>, paths: Vec<String>) -> Self
    {
        Self {rule,message,objects,paths,measured:None,limit:None,unit:"mm",sources:json!([]),location:None,details:json!({})}
    }

    fn location(mut self, value: Option<[f64; 2]>) -> Self
    {
        self.location = value;
        self
    }

    fn measured(mut self, value: f64) -> Self
    {
        self.measured = Some(value);
        self
    }

    fn limit_value(mut self, value: f64) -> Self
    {
        self.limit = Some(value);
        self
    }

    fn sources(mut self, value: Value) -> Self
    {
        self.sources = value;
        self
    }

    fn details(mut self, value: Value) -> Self
    {
        self.details = value;
        self
    }

    fn unit(mut self, value: &'a str) -> Self
    {
        self.unit = value;
        self
    }
}

struct Report<'a>
{
    document: &'a Value,
    scope: Value,
    issues: Vec<Option<Value>>,
}

impl Report<'_>
{
    fn unevaluated(&mut self)
    {
        if self.issues.len() < MAX_ISSUES
        {
            self.issues.push(None);
        }
    }

    fn failed(&mut self, check: Check<'_>) -> Result<()>
    {
        let index = if self.issues.len() == MAX_ISSUES
        {
            let Some(index) = self.issues.iter().position(Option::is_none) else
            {
                return Ok(());
            };
            index
        }
        else
        {
            self.issues.push(None);
            self.issues.len()-1
        };
        let mut row = json!({"rule":check.rule,"status":"failed","message":check.message,
            "object_ids":check.objects,"field_paths":check.paths,"measured":check.measured,"limit":check.limit,
            "unit":check.unit,"source_refs":check.sources,"location_mm":check.location,"details":check.details});
        let mut identity = row.clone();
        identity["revision"] = self.document["revision_id"].clone();
        identity["scope"] = self.scope.clone();
        row["id"] = json!(canonical_hash(&identity)?);
        row["severity"] = json!("blocking");
        self.issues[index] = Some(row);
        Ok(())
    }

    fn limit(&mut self, check: Check<'_>, measured: Option<f64>, raw: &Value, maximum: bool, unit: &str, guard: f64) -> Result<()>
    {
        if raw["status"] == "not_applicable"
        {
            return Ok(());
        }
        let limit = raw["value_si"].as_f64().map(|value| if unit == "mm" {value*1000.0} else {value});
        self.bound(check,measured,limit,maximum,guard,raw["source_refs"].clone(),unit)
    }

    fn bound(&mut self, check: Check<'_>, measured: Option<f64>, limit: Option<f64>, maximum: bool,
        guard: f64, sources: Value, unit: &str) -> Result<()>
    {
        let Some((measured,limit)) = measured.zip(limit).filter(|(value,limit)| value.is_finite() && limit.is_finite()) else
        {
            self.unevaluated();
            return Ok(());
        };
        let difference = (measured-limit).abs();
        if difference > 0.0 && difference <= guard
        {
            self.unevaluated();
        }
        else if (maximum && measured > limit) || (!maximum && measured < limit)
        {
            self.failed(Check {message:"선언한 강제 한계를 위반합니다.",measured:Some(measured),limit:Some(limit),
                sources,unit,..check})?;
        }
        Ok(())
    }
}
