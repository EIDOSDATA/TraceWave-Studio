//! @brief 목적별 공개 설계 검증에서 미정 입력과 확인된 제약 위반을 보고한다.

use crate::{Error, Result, canonical_hash, physical_setup};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

use super::Project;

pub(super) mod board_limits;
mod declared;
pub(in crate::project) use declared::parameter_bounds;
pub(super) use declared::{layout_clearance,route};
pub(in crate::project) use declared::{check_connections, check_manufacturing};
pub(crate) use declared::native_segment_gap;

impl Project
{
    /// @brief 현재 편집 개정을 읽어 데스크톱과 공개 검증에서 사용하는 같은 진단을 반환한다.
    pub fn desktop_design_problems(&self, purpose: &str) -> Result<Value>
    {
        let document = self.read_revision(self.head())?;
        let purpose = DesignPurpose::parse(&json!(purpose))?;
        let mut result = validate(&document, purpose)?;
        result["blocking_count"] = result["diagnostic_count"].clone();
        match check_rules(&document, &json!({"inclusion":purpose.inclusions().0}))
        {
            Ok(rules) =>
            {
                let pending = rules["counts"]["not_evaluated"].as_u64().unwrap_or_default();
                let combined = result["diagnostic_count"].as_u64().unwrap_or_default() + pending;
                let diagnostics = result["diagnostics"].as_array_mut().expect("입력 진단 목록");
                diagnostics.extend(rows(&rules["issues"]).iter().filter(|issue| issue["status"] == "not_evaluated")
                    .map(|issue| json!({"code":"DRC","severity":"warning","message_ko":issue["message"],
                        "entity_ids":issue["object_ids"],"field_paths":issue["field_paths"],"details":issue})));
                diagnostics.truncate(MAX_DIAGNOSTICS);
                let displayed = diagnostics.len() as u64;
                result["not_evaluated_count"] = json!(pending);
                result["diagnostic_count"] = json!(combined);
                result["diagnostics_truncated"] = json!(displayed < combined);
            }
            Err(error) => result["rule_check_error"] = json!(error.to_string()),
        }
        Ok(result)
    }
}

/// @brief 도메인 검사 결과를 현재 개정에 대한 읽기 요청으로 제공한다.
pub(super) fn check_rules(document: &Value, data: &Value) -> Result<Value>
{
    declared::check(document, data)
}

pub(crate) const PROFILE: &str = "rfad.design/0.1";
const MAX_DIAGNOSTICS: usize = 64;

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DesignPurpose
{
    Geometry,
    Step,
    Em,
}

impl DesignPurpose
{
    pub(crate) fn parse(input: &Value) -> Result<Self>
    {
        match input.as_str()
        {
            Some("geometry") => Ok(Self::Geometry),
            Some("step") => Ok(Self::Step),
            Some("em") => Ok(Self::Em),
            _ => Err(Error::Unsupported("초기 설계 검증은 rfad.design/0.1의 geometry/step/em 목적을 지원합니다.")),
        }
    }

    fn inclusions(self) -> (&'static str, Option<&'static str>)
    {
        match self
        {
            Self::Geometry => ("all", None),
            Self::Step => ("export", Some("include_in_export")),
            Self::Em => ("em", Some("include_in_em")),
        }
    }
}

/// @brief 공개 설계 검증과 템플릿 후보가 동일한 목적별 입력 검사를 사용한다.
pub(super) fn preflight(document: &Value, purpose: DesignPurpose) -> Result<Vec<Value>>
{
    let mut preflight = Preflight { document, diagnostics: Vec::new() };
    preflight.board()?;
    let geometries: Vec<_> = rows(&document["geometry"]).iter()
        .filter(|row| purpose.inclusions().1.is_none_or(|flag| row[flag] == true)).collect();
    preflight.geometry(&geometries, purpose)?;
    if purpose != DesignPurpose::Geometry
    {
        preflight.stackup()?;
    }
    if purpose == DesignPurpose::Em
    {
        preflight.electrical(&geometries)?;
    }
    preflight.physical(purpose)?;
    let mut diagnostics = preflight.diagnostics;
    diagnostics.extend(declared::violations(document, purpose, &geometries)?);
    Ok(diagnostics)
}

/// @brief 공개 해석에서 선언된 설계 규칙의 확인된 위반만 차단한다.
pub(super) fn declared_em_diagnostics(document: &Value) -> Result<Vec<Value>>
{
    let geometry: Vec<_> = rows(&document["geometry"]).iter().filter(|row| row["include_in_em"] == true).collect();
    declared::violations(document, DesignPurpose::Em, &geometry)
}

/// @brief 접수한 원본의 차단 진단만 반환하며 CAD 또는 해석 검증 상태를 바꾸지 않는다.
pub(super) fn validate(document: &Value, purpose: DesignPurpose) -> Result<Value>
{
    let mut diagnostics = preflight(document,purpose)?;
    let count = diagnostics.len();
    diagnostics.truncate(MAX_DIAGNOSTICS);
    let next = match purpose
    {
        DesignPurpose::Geometry => "geometry.build",
        DesignPurpose::Step => "export.preview",
        DesignPurpose::Em => "solver.plan",
    };
    Ok(json!({"revision_id":document["revision_id"],"revision_hash":canonical_hash(document)?,"purpose":purpose,
        "profile":PROFILE,"input_status":if count == 0 {"valid"} else {"blocked"},
        "diagnostics":diagnostics,"diagnostic_count":count,"diagnostics_truncated":count > MAX_DIAGNOSTICS,
        "solver_ready":false,"validation_scope":"input_only","next_validation":next}))
}

/// @brief 일반 자료 작업의 실패 기록에 설계 검증의 공개 진단 형식을 유지한다.
pub(super) fn job_error(error: &Error) -> Value
{
    let text = error.to_string();
    let (mut code,message) = text.split_once(' ').unwrap_or(("E_DISK",text.as_str()));
    if matches!(error, Error::Io(_))
    {
        code = "E_DISK";
    }
    json!({"code":code,"severity":"blocking","message_ko":message,
        "entity_ids":[],"field_paths":[],"details":{},
        "suggested_actions":["현재 상태와 오류 원인을 확인한 후 다시 요청하십시오."],
        "recoverable":!matches!(code,"E_HASH" | "E_VERSION")})
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn id(value: &Value) -> &str
{
    value["id"].as_str().unwrap_or_default()
}

/// @brief 원본의 미정 수량을 유지하고 보존된 인용형 매개변수를 SI로 읽는다.
pub(super) fn scalar(document: &Value, raw: &Value, dimension: &str) -> Result<Option<f64>>
{
    let quantity = if let Some(parameter) = raw["parameter_id"].as_str()
    {
        document["parameters"][parameter].get("quantity").ok_or(Error::Schema("참조한 매개변수가 없습니다."))?
    }
    else
    {
        raw
    };
    if quantity["dimension"] != dimension
    {
        return Err(Error::Unit("필드의 물리 차원과 수량이 일치하지 않습니다."));
    }
    if quantity["value_si"].is_null()
    {
        return Ok(None);
    }
    quantity["value_si"].as_f64().filter(|value| value.is_finite()).map(Some)
        .ok_or(Error::Unit("저장된 SI 값은 유한해야 합니다."))
}

struct Preflight<'a>
{
    document: &'a Value,
    diagnostics: Vec<Value>,
}

impl Preflight<'_>
{
    fn missing(&mut self, code: &str, field: &str, message: &str)
    {
        self.diagnostics.push(json!({"code":code,"severity":"blocking","message_ko":message,
            "entity_ids":[],"field_paths":[field],"details":{"field_path":field},
            "suggested_actions":["현재 상태와 오류 원인을 확인한 후 다시 요청하십시오."],"recoverable":true}));
    }

    fn required(&mut self, raw: &Value, dimension: &str, field: &str, code: &str) -> Result<()>
    {
        if scalar(self.document, raw, dimension)?.is_none()
        {
            self.missing(code, field, "해당 목적에 필요한 입력이 미정입니다.");
        }
        Ok(())
    }

    fn coordinates(&mut self, raw: &Value, prefix: &str, code: &str) -> Result<()>
    {
        for (index, quantity) in rows(raw).iter().enumerate()
        {
            self.required(quantity, "length", &format!("{prefix}[{index}]"), code)?;
        }
        Ok(())
    }

    fn board(&mut self) -> Result<()>
    {
        let board = &self.document["board"];
        if board.is_null()
        {
            self.missing("E_GEOMETRY", "board", "기판 형상이 필요합니다.");
            return Ok(());
        }
        let outline = &board["outline"];
        match outline["kind"].as_str()
        {
            Some("rectangle") =>
            {
                for key in ["width", "height"]
                {
                    self.required(&outline[key], "length", &format!("board.outline.{key}"), "E_SCHEMA")?;
                }
            }
            Some("circle") =>
            {
                self.required(&outline["radius"], "length", "board.outline.radius", "E_SCHEMA")?;
                self.coordinates(&outline["center"], "board.outline.center", "E_SCHEMA")?;
            }
            Some("polygon") =>
            {
                for (index, point) in rows(&outline["outer"]).iter().enumerate()
                {
                    self.coordinates(point, &format!("board.outline.outer[{index}]"), "E_SCHEMA")?;
                }
            }
            _ => return Err(Error::Schema("기판 외곽 형식이 유효하지 않습니다.")),
        }
        Ok(())
    }

    fn geometry(&mut self, geometries: &[&Value], purpose: DesignPurpose) -> Result<()>
    {
        if geometries.is_empty()
        {
            self.missing("E_GEOMETRY", "geometry", "목적에 포함할 도체 패턴이 필요합니다.");
        }
        for row in geometries
        {
            let prefix = format!("geometry.{}", id(row));
            let kind = row["kind"].as_str();
            if matches!(kind, Some("line_path" | "arc_path"))
            {
                self.required(&row["width"], "length", &format!("{prefix}.width"), "E_SCHEMA")?;
            }
            let fields: &[&str] = match kind
            {
                Some("line_path") => &["start", "end"],
                Some("planar_region") =>
                {
                    let loops = std::iter::once(&row["outer"]).chain(rows(&row["holes"]));
                    for (index, boundary) in loops.enumerate()
                    {
                        for (point_index, point) in rows(boundary).iter().enumerate()
                        {
                            self.coordinates(point, &format!("{prefix}.loop[{index}][{point_index}]"), "E_SCHEMA")?;
                        }
                    }
                    &[]
                }
                Some("arc_path" | "pad" | "via") => &["center"],
                _ => return Err(Error::Schema("도체 형식이 유효하지 않습니다.")),
            };
            for field in fields
            {
                self.coordinates(&row[*field], &format!("{prefix}.{field}"), "E_SCHEMA")?;
            }
            match kind
            {
                Some("arc_path") =>
                {
                    self.required(&row["radius"], "length", &format!("{prefix}.radius"), "E_SCHEMA")?;
                    for field in ["start_angle", "sweep_angle"]
                    {
                        self.required(&row[field], "angle", &format!("{prefix}.{field}"), "E_SCHEMA")?;
                    }
                }
                Some("pad") =>
                {
                    self.coordinates(&row["size"], &format!("{prefix}.size"), "E_SCHEMA")?;
                    self.required(&row["rotation"], "angle", &format!("{prefix}.rotation"), "E_SCHEMA")?;
                }
                Some("via") =>
                {
                    for field in ["finished_hole_diameter", "plating_thickness"]
                    {
                        self.required(&row[field], "length", &format!("{prefix}.{field}"), "E_SCHEMA")?;
                    }
                    if purpose != DesignPurpose::Geometry && rows(&row["pad_ids"]).len() < 2
                    {
                        self.missing("E_CONNECTIVITY", &format!("{prefix}.pad_ids"),
                            "비아 양끝에 연결할 실제 패드를 지정하십시오.");
                    }
                }
                _ => (),
            }
        }
        Ok(())
    }

    fn stackup(&mut self) -> Result<()>
    {
        let stackup = rows(&self.document["stackup"]);
        if stackup.is_empty()
        {
            self.missing("E_GEOMETRY", "stackup", "물리 적층이 필요합니다.");
        }
        for layer in stackup
        {
            for field in ["z_min", "thickness"]
            {
                self.required(&layer[field], "length", &format!("stackup.{}.{field}", id(layer)), "E_SCHEMA")?;
            }
        }
        Ok(())
    }

    fn electrical(&mut self, geometries: &[&Value]) -> Result<()>
    {
        let materials: BTreeMap<_, _> = rows(&self.document["materials"]).iter().map(|row| (id(row), row)).collect();
        let mut used = BTreeMap::<&str, MaterialUse>::new();
        for layer in rows(&self.document["stackup"])
        {
            if let Some(identity) = layer["material_id"].as_str()
            {
                let usage = used.entry(identity).or_default();
                if layer["role"] == "conductor"
                {
                    usage.conductor = true;
                }
                else
                {
                    usage.dielectric = true;
                }
            }
            else
            {
                self.missing("E_MATERIAL_UNKNOWN", &format!("stackup.{}.material_id", id(layer)),
                    "층에 명시적 물성 모델이 필요합니다.");
            }
        }
        for row in geometries
        {
            if row["net_id"].is_null()
            {
                self.missing("E_CONNECTIVITY", &format!("geometry.{}.net_id", id(row)),
                    "도체의 의도된 net을 지정해야 합니다.");
            }
            let via = row["kind"] == "via";
            if let Some(identity) = row["material_ref"].as_str()
            {
                let usage = used.entry(identity).or_default();
                usage.conductor = true;
                usage.volume |= via;
            }
            else if via
            {
                self.missing("E_MATERIAL_UNKNOWN", &format!("geometry.{}.material_ref", id(row)),
                    "비아 도금 재료를 명시하십시오.");
            }
        }
        let mut bands = Vec::new();
        for (identity, usage) in used
        {
            let material = materials.get(identity).ok_or(Error::Schema("참조한 재료가 없습니다."))?;
            let prefix = format!("materials.{identity}");
            bands.push((identity, self.band(&material["validity_hz"])?));
            let total_loss = material["model"] == "isotropic_constant_total_tan_delta";
            if total_loss && usage.conductor
            {
                self.missing("E_UNSUPPORTED", &format!("{prefix}.model"),
                    "총 손실 탄젠트 모델은 유전체 전용이며 도체에 사용할 수 없습니다.");
                continue;
            }
            for (field, dimension, needed) in [
                ("conductivity", "conductivity", !total_loss),
                ("epsilon_r", "dimensionless", usage.dielectric || usage.volume),
                ("tan_delta", "dimensionless", usage.dielectric),
            ]
            {
                if needed
                {
                    self.required(&material[field], dimension, &format!("{prefix}.{field}"), "E_MATERIAL_UNKNOWN")?;
                }
            }
            self.required_band(&material["validity_hz"], &prefix, "E_MATERIAL_RANGE")?;
        }
        self.ports(geometries, &bands)
    }

    fn required_band(&mut self, value: &Value, prefix: &str, code: &str) -> Result<()>
    {
        for field in ["min", "max"]
        {
            self.required(&value[field], "frequency", &format!("{prefix}.validity_hz.{field}"), code)?;
        }
        Ok(())
    }

    fn band(&self, value: &Value) -> Result<Option<(f64, f64)>>
    {
        Ok(scalar(self.document, &value["min"], "frequency")?
            .zip(scalar(self.document, &value["max"], "frequency")?))
    }

    fn ports(&mut self, geometries: &[&Value], bands: &[(&str, Option<(f64, f64)>)]) -> Result<()>
    {
        let ports = rows(&self.document["ports"]);
        if ports.is_empty()
        {
            self.missing("E_PORT", "ports", "단일 급전 포트가 필요합니다.");
        }
        for port in ports
        {
            let prefix = format!("ports.{}", id(port));
            if let Some(excitation) = port.get("excitation_box")
            {
                for key in ["start", "stop"]
                {
                    self.coordinates(&excitation[key], &format!("{prefix}.excitation_box.{key}"), "E_PORT")?;
                }
            }
            else
            {
                self.missing("E_PORT", &format!("{prefix}.excitation_box"),
                    "실제 급전 시작/끝 좌표를 지정해야 합니다.");
            }
            self.required(&port["resistance"], "impedance", &format!("{prefix}.resistance"), "E_PORT")?;
            self.required_band(&port["validity_hz"], &prefix, "E_PORT")?;
            if ["positive_geometry_id", "reference_geometry_id"].iter()
                .any(|key| !geometries.iter().any(|row| row["id"] == port[*key]))
            {
                self.missing("E_PORT", &prefix, "포트의 두 도체를 EM 모델에 포함해야 합니다.");
            }
            if let Some((lower, upper)) = self.band(&port["validity_hz"])?
            {
                for (identity, band) in bands
                {
                    if band.is_some_and(|(minimum, maximum)| lower < minimum || upper > maximum)
                    {
                        self.missing("E_MATERIAL_RANGE", &format!("materials.{identity}.validity_hz"),
                            "포트 검증 대역이 재료 모델의 유효 대역을 벗어납니다.");
                    }
                }
            }
        }
        Ok(())
    }

    fn physical(&mut self, purpose: DesignPurpose) -> Result<()>
    {
        let setup = physical_setup::model(self.document)?;
        if purpose == DesignPurpose::Em
        {
            for row in rows(&physical_setup::em_exclusions(&setup)?)
            {
                if row["reason"] == "unsupported_in_profile"
                {
                    let section = row["section"].as_str().unwrap_or_default();
                    self.missing("E_UNSUPPORTED", &format!("{section}.{}.include_in_em", id(row)),
                        "현재 PCB 해석에서 표면층/외부 물체의 포함을 지원하지 않습니다.");
                }
            }
            return Ok(());
        }
        let flag = if purpose == DesignPurpose::Geometry {"visible"} else {"include_in_export"};
        let surfaces = rows(&setup["surfaces"]);
        if !surfaces.is_empty()
        {
            let stack = physical_setup::stack_review(self.document, &setup)?;
            for (row, interval) in surfaces.iter().zip(rows(&stack["surfaces"]))
            {
                if row[flag] != true
                {
                    continue;
                }
                let field = format!("surface.{}", id(row));
                if interval["interval_si"].is_null()
                {
                    self.missing("E_GEOMETRY", &field, "표면층의 기본 적층 z, 간격 또는 두께가 미정입니다.");
                }
                let rectangles = std::iter::once(row).filter(|row| row["coverage"] == "rectangle")
                    .chain(rows(&row["openings"]));
                for rectangle in rectangles
                {
                    if self.missing_lengths(rectangle, &["x", "y", "width", "height"])?
                    {
                        self.missing("E_GEOMETRY", &field, "표면층의 피복 또는 개구 치수가 미정입니다.");
                        break;
                    }
                }
            }
        }
        for row in rows(&setup["parts"]).iter()
            .filter(|row| row[flag] == true && row["scenario_id"] == setup["active_scenario_id"])
        {
            let keys: &[&str] = if row["kind"] == "box" {&["x", "y", "z", "width", "height", "depth"]} else {&["x", "y", "z"]};
            if self.missing_lengths(row, keys)? || scalar(self.document, &row["yaw"], "angle")?.is_none()
            {
                self.missing("E_GEOMETRY", &format!("part.{}", id(row)),
                    "외부 배치 좌표, 회전 또는 간이 형상 치수가 미정입니다.");
            }
        }
        Ok(())
    }

    fn missing_lengths(&self, row: &Value, keys: &[&str]) -> Result<bool>
    {
        for key in keys
        {
            if scalar(self.document, &row[*key], "length")?.is_none()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

#[derive(Default)]
struct MaterialUse
{
    conductor: bool,
    dielectric: bool,
    volume: bool,
}
