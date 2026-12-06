//! @brief 선언된 설계 제약과 기대 연결 및 제조 규칙의 판정을 조립한다.

use super::{DesignPurpose, id, rows};
use crate::project::drawing::mechanical::Mechanical;
use crate::project::network_import::quantity::unit_scale;
use crate::{Error, Result, canonical_bytes, canonical_hash, physical_setup};
use geometry::{Board, Footprint, mm};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

mod boundary;
mod connectivity;
mod geometry;
mod layout;

pub(in crate::project) use layout::layout_clearance;
mod manufacturing;
pub(in crate::project) mod route;

const BOARD_LIMITS: [(&str, &str); 4] = [
    ("board_width_max","기판 X 최대 크기"), ("board_height_max","기판 Y 최대 크기"),
    ("board_diameter_max","원형 기판 최대 지름"), ("board_thickness_max","적층 전체 최대 두께"),
];
const MAX_CHECKS: usize = 256;
const MAX_ISSUES: usize = 128;
const MAX_DTO_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status
{
    Passed,
    Failed,
    NotEvaluated,
    NotApplicable,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReportMode
{
    Full,
    Blocking,
    Connections,
    Manufacturing,
}

impl Status
{
    fn name(self) -> &'static str
    {
        match self
        {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::NotEvaluated => "not_evaluated",
            Self::NotApplicable => "not_applicable",
        }
    }
}

/// @brief 규칙을 켠 입력에 한해 개정과 검사 범위를 담은 차단 진단을 생성한다.
pub(super) fn violations(document: &Value, purpose: DesignPurpose, geometries: &[&Value]) -> Result<Vec<Value>>
{
    let declared = !rows(&document["connections"]).is_empty()
        || rows(&document["targets"]).iter().any(|target| target.get("constraints").is_some());
    if !declared && rows(&document["pcb"]["keepouts"]).is_empty()
    {
        return Ok(Vec::new());
    }
    let targets = target_ids(document);
    let scope = Scope {purpose, targets, manufacturing_profile: None};
    let (report, _, _) = evaluate(document, scope, geometries, ReportMode::Blocking)?;
    Ok(report.issues.into_iter().flatten().filter(|check| check["status"] == "failed" && (declared || check["rule"] == "pcb_keepout")).map(|check| {
        json!({"code":"E_DESIGN_CONSTRAINT","severity":"blocking","message_ko":check["message"],
            "entity_ids":check["object_ids"],"field_paths":check["field_paths"],"details":check,
            "suggested_actions":["제약/연결/DRC에서 현재 개정을 다시 검사하십시오."],"recoverable":true})
    }).collect())
}

/// @brief 해석에 사용한 선분의 공통 거리와 양쪽 최근접점을 계산한다.
pub(crate) fn native_segment_gap(left: [[f64;2];2], right: [[f64;2];2]) -> (f64,[f64;2],[f64;2])
{
    let witness = boundary::separation(boundary::Curve::Segment(left[0],left[1]), boundary::Curve::Segment(right[0],right[1]));
    (witness.distance,witness.left,witness.right)
}

fn error_message(error: &str) -> &str
{
    error.split_once(' ').map_or(error, |(_,message)| message)
}

fn target_ids(document: &Value) -> BTreeSet<&str>
{
    rows(&document["targets"]).iter().map(id).collect()
}

struct Scope<'a>
{
    purpose: DesignPurpose,
    targets: BTreeSet<&'a str>,
    manufacturing_profile: Option<&'a str>,
}

/// @brief 선택한 현재 개정의 규칙 판정과 검사 범위를 계산한다.
pub(super) fn check(document: &Value, data: &Value) -> Result<Value>
{
    check_with(document, data, ReportMode::Full)
}

pub(in crate::project) fn check_connections(document: &Value, inclusion: &str) -> Result<Value>
{
    check_with(document, &json!({"inclusion":inclusion,"target_ids":[],"manufacturing_profile_id":null}), ReportMode::Connections)
}

pub(in crate::project) fn check_manufacturing(document: &Value, profile: uuid::Uuid, inclusion: &str) -> Result<Value>
{
    check_with(document, &json!({"inclusion":inclusion,"target_ids":[],"manufacturing_profile_id":profile}), ReportMode::Manufacturing)
}

fn check_with(document: &Value, data: &Value, mode: ReportMode) -> Result<Value>
{
    let purpose = match data["inclusion"].as_str()
    {
        Some("all") => DesignPurpose::Geometry,
        Some("em") => DesignPurpose::Em,
        Some("export") => DesignPurpose::Step,
        _ => return Err(Error::Unsupported("기본 DRC의 포함 범위를 지원하지 않습니다.")),
    };
    let known = target_ids(document);
    let targets = if data["target_ids"].is_null()
    {
        known
    }
    else
    {
        let selected = rows(&data["target_ids"]);
        let targets: BTreeSet<_> = selected.iter().filter_map(Value::as_str).collect();
        if selected.len() != targets.len() || !targets.is_subset(&known)
        {
            return Err(Error::Conflict("검사 목표가 없거나 중복됩니다."));
        }
        targets
    };
    let manufacturing_profile = data["manufacturing_profile_id"].as_str();
    if manufacturing_profile.is_some_and(|key| !rows(&document["manufacturing_profiles"]).iter().any(|row| id(row) == key))
    {
        return Err(Error::Conflict("선택한 제조 규칙이 없습니다."));
    }
    let geometries: Vec<_> = rows(&document["geometry"]).iter().filter(|row| {
        purpose.inclusions().1.is_none_or(|flag| row[flag] == true)
    }).collect();
    let (report, connectivity, statistics) = evaluate(document, Scope {purpose, targets, manufacturing_profile}, &geometries, mode)?;
    report.result(connectivity, statistics)
}

fn evaluate<'a>(document: &'a Value, scope: Scope<'_>, geometries: &[&'a Value], mode: ReportMode) -> Result<(Report<'a>, Value, Value)>
{
    let mut report = Report::new(document, json!({"inclusion":scope.purpose.inclusions().0,
        "target_ids":scope.targets,"manufacturing_profile_id":scope.manufacturing_profile}), mode);
    let profiles = constraints(document, &scope, &mut report)?;
    let board = Board::read(document);
    let cutting = !rows(&document["board"]["cutouts"]).is_empty() || !rows(&document["pcb"]["holes"]).is_empty();
    let mechanical = cutting.then(|| Mechanical::read(document)).transpose();
    let mut shapes = Vec::new();
    let mut unknown = Vec::new();
    if geometries.is_empty()
    {
        report.add(Status::NotEvaluated, Check::new("geometry_coverage", "검사 범위에 도체 형상이 없습니다.", vec![], vec!["geometry".into()]))?;
    }
    for &row in geometries
    {
        let identity = id(row);
        let resolved = mechanical.as_ref().map_err(ToString::to_string).and_then(|mechanical| {
            Footprint::read_geometry(document, row, mechanical.as_ref()).map_err(|error| error.to_string())
        });
        let shape = match resolved
        {
            Ok(shape) => shape,
            Err(message) =>
            {
                unknown.push(identity);
                report.add(Status::NotEvaluated, Check::new("geometry_coverage", error_message(&message),
                    vec![identity], vec![format!("geometry.{identity}")]))?;
                continue;
            }
        };
        let clearance = board.as_ref().and_then(|board| board.clearance(&shape));
        let check = Check {
            measured: clearance.map(|(distance,_)| distance),
            limit: Some(0.0),
            ..Check::new("board_containment", "", vec![identity], vec![format!("geometry.{identity}"),"board.outline".into()])
                .location(clearance.map(|(_,p)| p)).sources(json!(["RFAD-D0-3.4/FN-009"]))
        };
        report.bound(check, false, shape.guard)?;
        shapes.push(shape);
    }
    let max_clearance = profiles.iter().filter_map(|profile| profile["rules"]["minimum_clearance"]["value_si"].as_f64())
        .filter(|limit| *limit <= 2000.0).map(|limit| limit * 1000.0).fold(0.0,f64::max);
    let mut contacts = connectivity::contacts(document,&shapes,&unknown,max_clearance,&mut report)?;
    let vias = connectivity::vias(document,&shapes,&mut contacts,&mut report)?;
    contacts.expected(document,&mut report)?;
    manufacturing::evaluate(&profiles,board.as_ref(),&shapes,&contacts,&vias,&unknown,&mut report)?;
    manufacturing::keepouts(document,&shapes,&mut report)?;
    if mode != ReportMode::Blocking
    {
        let stats = contacts.statistics(shapes.len(), unknown.len(), rows(&document["geometry"]).len()-geometries.len());
        let connectivity = contacts.graph(&unknown);
        return Ok((report, connectivity, stats));
    }
    Ok((report, Value::Null, Value::Null))
}

fn constraints<'a>(document: &'a Value, scope: &Scope<'_>, report: &mut Report<'_>) -> Result<Vec<&'a Value>>
{
    let mut profiles: BTreeSet<_> = scope.manufacturing_profile.into_iter().collect();
    let sizes = board_sizes(document);
    for target in rows(&document["targets"]).iter().filter(|target| scope.targets.contains(id(target)))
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
                let status = match actual
                {
                    None => Status::NotEvaluated,
                    Some(value) if value.fract() == 0.0 => Status::Passed,
                    _ => Status::Failed,
                };
                report.add(status, Check {measured:actual, ..Check::new("parameter_integer","무차원 정수 제약을 검사합니다.",
                    vec![id(target),parameter_id],vec![format!("parameters.{parameter_id}")])
                    .sources(row["source_refs"].clone()).unit("1")})?;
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

/// @brief 전체 판정 건수와 서버가 전송할 행 수를 독립적으로 관리한다.
struct Report<'a>
{
    document: &'a Value,
    scope: Value,
    mode: ReportMode,
    counts: [usize; 4],
    rules: BTreeMap<String, [usize; 4]>,
    checks: Vec<Value>,
    issues: Vec<Option<Value>>,
}

impl<'a> Report<'a>
{
    fn new(document: &'a Value, scope: Value, mode: ReportMode) -> Self
    {
        Self { document, scope, mode, counts: [0; 4], rules: BTreeMap::new(), checks: Vec::new(), issues: Vec::new() }
    }

    fn failed(&mut self, check: Check<'_>) -> Result<()>
    {
        self.add(Status::Failed, check)
    }

    fn add(&mut self, status: Status, check: Check<'_>) -> Result<()>
    {
        if self.mode == ReportMode::Connections && check.details["connection_id"].is_null()
        {
            return Ok(());
        }
        if self.mode == ReportMode::Manufacturing
        {
            if check.details["profile_id"].is_null() && check.rule != "manufacturing_coverage"
            {
                return Ok(());
            }
            if let Some(counts) = self.rules.get_mut(check.rule)
            {
                counts[status as usize] += 1;
            }
            else
            {
                let mut counts = [0; 4];
                counts[status as usize] = 1;
                self.rules.insert(check.rule.to_owned(), counts);
            }
        }
        self.counts[status as usize] += 1;
        let retain_check = self.mode != ReportMode::Blocking && self.checks.len() < MAX_CHECKS;
        let issue_index = match status
        {
            Status::Failed if self.issues.len() == MAX_ISSUES =>
                self.issues.iter().position(|row| row.as_ref().is_none_or(|row| row["status"] != "failed")),
            Status::Failed | Status::NotEvaluated if self.issues.len() < MAX_ISSUES => Some(self.issues.len()),
            _ => None,
        };
        if !retain_check && issue_index.is_none()
        {
            return Ok(());
        }
        if self.mode == ReportMode::Blocking && status == Status::NotEvaluated
        {
            self.store_issue(issue_index, None);
            return Ok(());
        }
        let mut row = json!({"rule":check.rule,"status":status.name(),"message":check.message,
            "object_ids":check.objects,"field_paths":check.paths,"measured":check.measured,"limit":check.limit,
            "unit":check.unit,"source_refs":check.sources,"location_mm":check.location,"details":check.details});
        let mut identity = row.clone();
        identity["revision"] = self.document["revision_id"].clone();
        identity["scope"] = self.scope.clone();
        row["id"] = json!(canonical_hash(&identity)?);
        row["severity"] = json!(match status
        {
            Status::Failed => "blocking",
            Status::NotEvaluated => "warning",
            _ => "info",
        });
        if retain_check
        {
            self.checks.push(row.clone());
        }
        self.store_issue(issue_index, Some(row));
        Ok(())
    }

    fn store_issue(&mut self, index: Option<usize>, row: Option<Value>)
    {
        if let Some(index) = index
        {
            if index == self.issues.len()
            {
                self.issues.push(row);
            }
            else
            {
                self.issues[index] = row;
            }
        }
    }

    fn limit(&mut self, check: Check<'_>, measured: Option<f64>, raw: &Value, maximum: bool, unit: &str, guard: f64) -> Result<()>
    {
        let limit = raw["value_si"].as_f64().map(|value| if unit == "mm" {value*1000.0} else {value});
        let check = Check {measured,limit,sources:raw["source_refs"].clone(),unit,..check};
        if raw["status"] == "not_applicable"
        {
            return self.add(Status::NotApplicable, Check {message:"명시적으로 적용하지 않는 제약입니다.", ..check});
        }
        self.bound(check, maximum, guard)
    }

    fn bound(&mut self, mut check: Check<'_>, maximum: bool, guard: f64) -> Result<()>
    {
        check.measured = check.measured.filter(|value| value.is_finite());
        check.limit = check.limit.filter(|value| value.is_finite());
        let (status, message) = match check.measured.zip(check.limit)
        {
            None => (Status::NotEvaluated,"필요한 한계 또는 측정 치수가 미정/미지원입니다."),
            Some((measured,limit)) if (measured-limit).abs() > 0.0 && (measured-limit).abs() <= guard =>
                (Status::NotEvaluated,"float64 경계 보호 구간이므로 합격을 확정하지 않습니다."),
            Some((measured,limit)) if (maximum && measured > limit) || (!maximum && measured < limit) =>
                (Status::Failed,"선언한 강제 한계를 위반합니다."),
            _ => (Status::Passed,"선언한 한계를 만족합니다."),
        };
        self.add(status, Check {message, ..check})
    }

    fn result(self, connectivity: Value, statistics: Value) -> Result<Value>
    {
        let [_, failed, not_evaluated, _] = self.counts;
        let check_count: usize = self.counts.iter().sum();
        let issue_count = failed + not_evaluated;
        let status = if failed > 0 { Status::Failed } else if not_evaluated > 0 { Status::NotEvaluated } else { Status::Passed };
        let mut result = json!({"profile":"rfad.design-checks/0.1","project_id":self.document["project_id"],
            "revision_id":self.document["revision_id"],"revision_hash":canonical_hash(self.document)?,
            "scope":self.scope,"status":status.name(),"counts":json_counts(self.counts),"check_count":check_count,"issue_count":issue_count,
            "checks_truncated":check_count > self.checks.len(),"issues_truncated":issue_count > self.issues.len(),
            "checks":self.checks,"issues":self.issues,"connectivity":connectivity,"statistics":statistics,
            "geometry_method":"analytic_segments_circular_arcs_float64","numeric_guard_is_metrology_uncertainty":false,
            "automatic_repair":false,"solver_ready":false,"physics_verified":false,"manufacturing_verified":false});
        if self.mode == ReportMode::Manufacturing
        {
            result["rule_counts"] = Value::Object(self.rules.into_iter().map(|(key, counts)| (key, json_counts(counts))).collect());
            return Ok(result);
        }
        if self.mode == ReportMode::Connections
        {
            return Ok(result);
        }
        while canonical_bytes(&result)?.len() > MAX_DTO_BYTES
        {
            let key = if rows(&result["checks"]).is_empty() { "issues" } else { "checks" };
            let entries = result[key].as_array_mut().expect("검사 결과 목록이 필요합니다.");
            if entries.is_empty()
            {
                return Err(Error::Resource("설계 규칙 응답이 256 KiB 상한을 초과했습니다."));
            }
            entries.truncate(entries.len().saturating_sub(16));
            result[format!("{key}_truncated")] = json!(true);
        }
        Ok(result)
    }
}

fn json_counts([passed, failed, not_evaluated, not_applicable]: [usize; 4]) -> Value
{
    json!({"passed":passed,"failed":failed,"not_evaluated":not_evaluated,"not_applicable":not_applicable})
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn desktop_connection_results_keep_expected_status_after_many_geometry_checks() -> Result<()>
    {
        let document = json!({"project_id":"project","revision_id":"revision"});
        let mut report = Report::new(&document, json!({"inclusion":"all"}), ReportMode::Connections);
        for _ in 0..MAX_CHECKS + 1
        {
            report.add(Status::Passed, Check::new("board_containment", "", Vec::new(), Vec::new()))?;
        }

        report.add(Status::Passed, Check::new("expected_isolated", "", Vec::new(), vec!["connections.rule".to_owned()])
            .details(json!({"connection_id":"rule"})))?;
        let result = report.result(Value::Null, Value::Null)?;
        assert_eq!(result["counts"]["passed"], 1);
        assert_eq!(result["checks"][0]["details"]["connection_id"], "rule");
        assert_eq!(result["checks_truncated"], false);
        Ok(())
    }

    #[test]
    fn desktop_manufacturing_rules_count_past_the_display_limit() -> Result<()>
    {
        let document = json!({"project_id":"project","revision_id":"revision"});
        let mut report = Report::new(&document, json!({"inclusion":"all"}), ReportMode::Manufacturing);
        report.add(Status::Failed, Check::new("board_containment", "", Vec::new(), Vec::new()))?;
        let width = || Check::new("minimum_width", "", Vec::new(), vec!["manufacturing_profiles.profile.rules.minimum_width".to_owned()])
            .details(json!({"profile_id":"profile"}));
        for _ in 0..MAX_CHECKS + 1
        {
            report.add(Status::Passed, width())?;
        }
        report.add(Status::Failed, width())?;
        let result = report.result(Value::Null, Value::Null)?;
        assert_eq!(result["rule_counts"]["minimum_width"]["passed"], MAX_CHECKS + 1);
        assert_eq!(result["rule_counts"]["minimum_width"]["failed"], 1);
        assert_eq!(result["counts"]["failed"], 1);
        assert_eq!(result["checks_truncated"], true);
        assert_eq!(result["issues"][0]["rule"], "minimum_width");
        Ok(())
    }

    #[test]
    fn report_counts_preserve_failures_when_rows_are_truncated() -> Result<()>
    {
        let document = json!({"project_id":"project","revision_id":"revision"});
        let mut report = Report::new(&document, json!({"inclusion":"all"}), ReportMode::Full);
        for _ in 0..MAX_CHECKS
        {
            report.add(Status::NotEvaluated, Check::new("unknown","치수가 미정입니다.",vec![],vec![]))?;
        }
        let sources = json!(vec!["원문 보존".repeat(56); 12]);
        for _ in 0..37
        {
            report.failed(Check::new("required","선언한 강제 한계를 위반합니다.",vec![],vec![]).sources(sources.clone()))?;
        }

        let result = report.result(json!({}), json!({}))?;
        assert_eq!(result["check_count"], MAX_CHECKS + 37);
        assert_eq!(result["issue_count"], MAX_CHECKS + 37);
        assert_eq!(result["counts"]["failed"], 37);
        assert_eq!(result["status"], "failed");
        assert_eq!(result["checks_truncated"], true);
        assert_eq!(result["issues_truncated"], true);
        assert_eq!(result["issues"][0]["status"], "failed");
        assert_eq!(result["issues"][0]["source_refs"], sources);
        assert!(canonical_bytes(&result)?.len() <= MAX_DTO_BYTES);
        Ok(())
    }
}
