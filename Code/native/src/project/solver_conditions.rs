//! @brief 현재 개정의 저장 해석 조건과 실행이 봉인한 원래 조건을 공개한다.

use super::{DesignKind, MoveReceipt, Operation, PendingEdit, Project, canvas_scene::labels, design_validation::scalar,
    result_conditions::display_significant_number, solver_condition_comparison};
use crate::{Error, Result, archive::valid_digest, canonical_bytes, canonical_hash, physical_setup, solver::NATIVE_PCB_PROFILE};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use time::OffsetDateTime;
use unicode_casefold::UnicodeCaseFold;
use uuid::Uuid;

mod historical;
mod target_frequency;

#[cfg(test)]
mod tests;

pub(crate) const PROFILE: &str = "rfad.solver-conditions/0.1";
pub(crate) const READ: &str = "solver.conditions";
pub(crate) const SAVE: &str = "solver.conditions.save";
pub(crate) const INSERT: &str = "solver.conditions.insert";
pub(crate) const REMOVE: &str = "solver.conditions.remove";
pub(super) const INVALIDATION: &[&str] = &["revision","solver_conditions"];
const KEY: &str = "rfad.solver-conditions";

pub(super) fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// @brief 새 이름으로 적용할 데스크톱 격자의 수량, 경계와 선택적 국부 규칙 변경이다.
#[derive(serde::Serialize)]
pub struct DesktopGridSettings<'a>
{
    pub grid_mm: f64,
    pub air_padding_mm: f64,
    pub curve_tolerance_mm: f64,
    pub feature_subdivisions: Option<u64>,
    pub graded_air: Option<DesktopGradedAir>,
    pub pec_plane: Option<DesktopPecPlane>,
    pub boundary_conditions: Option<[&'a str; 6]>,
    pub local_mesh: Option<&'a [Value]>,
}

/// @brief 공기 격자의 셀 폭과 인접 셀 성장률을 설정한다.
#[derive(serde::Serialize)]
pub struct DesktopGradedAir
{
    pub air_cell_mm: f64,
    pub growth_ratio: f64,
}

/// @brief X 또는 Y축에 수직인 명시 급전 PEC 대칭면이다.
#[derive(serde::Serialize)]
pub struct DesktopPecPlane
{
    pub axis: &'static str,
    pub position_mm: f64,
}

enum DesktopConditionEdit<'a>
{
    Grid(DesktopGridSettings<'a>),
    Termination { max_timesteps: u64, end_criterion: f64 },
    Recording(RecordingKind, Option<&'a Value>),
    TargetBand(Uuid),
    ExecutedBand(Uuid),
}

enum RecordingKind
{
    Field,
    Radiation,
    PowerBalance,
}

impl RecordingKind
{
    fn identity(&self) -> (&'static [u8], &'static str)
    {
        match self
        {
            Self::Field => (b"desktop.solver.field", "field_probe"),
            Self::Radiation => (b"desktop.solver.radiation", "radiation"),
            Self::PowerBalance => (b"desktop.solver.power_balance", "power_balance"),
        }
    }
}

impl Project
{
    /// @brief 데스크톱은 저장 개정의 조건만 공용 조회에서 읽는다.
    pub fn desktop_saved_solver_conditions(&self, expected: Uuid) -> Result<Value>
    {
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("해석 조건을 읽을 저장 개정이 바뀌었습니다."));
        }
        let document = self.read_revision(expected)?;
        self.list_conditions(&document)
    }

    /// @brief 저장 개정에 사용자가 입력한 첫 조건 또는 추가 조건을 같은 변경 이력에 적용한다.
    pub fn create_desktop_solver_condition(&mut self, expected: Uuid, command: Uuid, name: &str, settings: &Value)
        -> Result<MoveReceipt>
    {
        let key = Uuid::new_v5(&command, b"desktop.solver.create");
        let input = json!({"name":name,"settings":settings});
        let hash = canonical_hash(&json!({"expected_revision":expected,"input":input}))?;
        self.reject_other_response_key(key, &hash, OffsetDateTime::now_utc().unix_timestamp())?;
        if let Some(receipt) = self.replay_or_check(key, command, expected, &hash)?
        {
            return Ok(receipt);
        }
        if expected != self.saved_revision()
        {
            return Err(Error::Conflict("새 해석 조건의 기준 저장 개정이 바뀌었습니다."));
        }
        self.commit_solver_condition(PendingEdit {
            request_key: key, request_hash: hash, command_id: command, revision_id: Uuid::new_v4(),
            changed_ids: Vec::new(), invalidation_set: None, history_action: None, native_command: None,
            public_expires_at: None,
        }, expected, &input)
    }

    /// @brief 저장 조건의 격자 수량과 경계 및 변경한 국부 규칙을 새 이름의 조건에 적용한다.
    pub fn apply_desktop_solver_grid(&mut self, expected: Uuid, source: Uuid, command: Uuid, name: &str,
        changes: DesktopGridSettings<'_>) -> Result<MoveReceipt>
    {
        self.apply_desktop_solver_condition(expected, source, command, name, DesktopConditionEdit::Grid(changes))
    }

    /// @brief 저장 조건에서 계산 단계와 에너지 종료 비율만 바꿔 새 이름으로 적용한다.
    pub fn apply_desktop_solver_termination(&mut self, expected: Uuid, source: Uuid, command: Uuid, name: &str,
        max_timesteps: u64, end_criterion: f64) -> Result<MoveReceipt>
    {
        self.apply_desktop_solver_condition(expected, source, command, name,
            DesktopConditionEdit::Termination { max_timesteps, end_criterion })
    }

    /// @brief 저장 조건에서 필드 기록만 교체하거나 제거하고 새 이름으로 적용한다.
    pub fn apply_desktop_solver_field(&mut self, expected: Uuid, source: Uuid, command: Uuid, name: &str,
        field_probe: Option<&Value>) -> Result<MoveReceipt>
    {
        self.apply_desktop_solver_condition(expected, source, command, name,
            DesktopConditionEdit::Recording(RecordingKind::Field, field_probe))
    }

    /// @brief 저장 조건에서 NF2FF 방사 기록만 교체하거나 제거하고 새 이름으로 적용한다.
    pub fn apply_desktop_solver_radiation(&mut self, expected: Uuid, source: Uuid, command: Uuid, name: &str,
        radiation: Option<&Value>) -> Result<MoveReceipt>
    {
        self.apply_desktop_solver_condition(expected, source, command, name,
            DesktopConditionEdit::Recording(RecordingKind::Radiation, radiation))
    }

    /// @brief 저장 조건에서 독립 손실의 상대 잔차 기준을 바꾸거나 제거한다.
    pub fn apply_desktop_solver_power_balance(&mut self, expected: Uuid, source: Uuid, command: Uuid, name: &str,
        power_balance: Option<&Value>) -> Result<MoveReceipt>
    {
        self.apply_desktop_solver_condition(expected, source, command, name,
            DesktopConditionEdit::Recording(RecordingKind::PowerBalance, power_balance))
    }

    /// @brief 저장 목표의 대역만 채택하고 기존 조건과 목표 원문의 식별자를 명령에 보존한다.
    pub fn apply_desktop_solver_target_band(&mut self, expected: Uuid, source: Uuid, target: Uuid, command: Uuid,
        name: &str) -> Result<MoveReceipt>
    {
        self.apply_desktop_solver_condition(expected, source, command, name, DesktopConditionEdit::TargetBand(target))
    }

    /// @brief 해시를 확인한 과거 실행의 주파수만 새 조건으로 재사용한다.
    pub fn apply_desktop_solver_executed_band(&mut self, expected: Uuid, source: Uuid, result: Uuid, command: Uuid,
        name: &str) -> Result<MoveReceipt>
    {
        self.apply_desktop_solver_condition(expected, source, command, name, DesktopConditionEdit::ExecutedBand(result))
    }

    fn apply_desktop_solver_condition(&mut self, expected: Uuid, source: Uuid, command: Uuid, name: &str,
        edit: DesktopConditionEdit<'_>) -> Result<MoveReceipt>
    {
        let (method, changes) = match &edit
        {
            DesktopConditionEdit::Grid(values) => (b"desktop.solver.grid".as_slice(), json!(values)),
            DesktopConditionEdit::Termination { max_timesteps, end_criterion } =>
                (b"desktop.solver.termination".as_slice(), json!({"max_timesteps":max_timesteps,"end_criterion":end_criterion})),
            DesktopConditionEdit::Recording(kind, value) =>
            {
                let (method, setting) = kind.identity();
                (method, json!({"remove":value.is_none(),(setting):value}))
            }
            DesktopConditionEdit::TargetBand(target) => (b"desktop.solver.target_band".as_slice(), json!({"target_id":target})),
            DesktopConditionEdit::ExecutedBand(result) => (b"desktop.solver.executed_band".as_slice(), json!({"artifact_id":result})),
        };
        let key = Uuid::new_v5(&command, method);
        let hash = canonical_hash(&json!({"expected_revision":expected,"source":source,"name":name,"settings":changes}))?;
        self.reject_other_response_key(key, &hash, OffsetDateTime::now_utc().unix_timestamp())?;
        if let Some(receipt) = self.replay_or_check(key, command, expected, &hash)?
        {
            return Ok(receipt);
        }
        if expected != self.saved_revision()
        {
            return Err(Error::Conflict("해석 조건 편집의 기준이 될 현재 저장 개정이 바뀌었습니다."));
        }
        let document = self.read_revision(expected)?;
        let source = records(&document).iter().find(|row| row["id"] == json!(source))
            .ok_or(Error::MissingArtifact("기준 해석 조건이 저장 개정에 없습니다."))?;
        let mut settings = source["settings"].as_object().cloned().ok_or(Error::Integrity("기준 해석 설정의 원문이 없습니다."))?;
        let mut command_source = None;
        match edit
        {
            DesktopConditionEdit::Grid(changes) => update_grid_settings(&mut settings, changes),
            DesktopConditionEdit::Termination { max_timesteps, end_criterion } =>
            {
                settings.insert("max_timesteps".to_owned(), json!(max_timesteps));
                settings.insert("end_criterion".to_owned(), json!(end_criterion));
            }
            DesktopConditionEdit::Recording(kind, value) =>
            {
                let (_, setting) = kind.identity();
                if let Some(value) = value
                {
                    settings.insert(setting.to_owned(), value.clone());
                }
                else
                {
                    settings.remove(setting);
                }
            }
            DesktopConditionEdit::TargetBand(target) =>
            {
                let adoption = target_frequency::adoption(&document, source, target)?;
                settings.insert("frequency_hz".to_owned(), adoption.frequency_hz);
                command_source = Some(("target_source", adoption.source));
            }
            DesktopConditionEdit::ExecutedBand(result) =>
            {
                let adoption = self.historical_adoption(source, result)?;
                settings.insert("frequency_hz".to_owned(), adoption.frequency_hz);
                command_source = Some(("executed_source", adoption.source));
            }
        }
        self.commit_solver_condition_with_source(PendingEdit {
            request_key: key, request_hash: hash, command_id: command, revision_id: Uuid::new_v4(),
            changed_ids: Vec::new(), invalidation_set: None, history_action: None, native_command: None,
            public_expires_at: None,
        }, expected, &json!({"name":name,"settings":settings}), command_source)
    }

    /// @brief 공개 요청과 Windows 해석 조건 편집에 같은 이름·설정 검사와 개정 이력을 적용한다.
    pub(super) fn commit_solver_condition(&mut self, pending: PendingEdit, expected: Uuid, input: &Value) -> Result<MoveReceipt>
    {
        self.commit_solver_condition_with_source(pending, expected, input, None)
    }

    fn commit_solver_condition_with_source(&mut self, pending: PendingEdit, expected: Uuid, input: &Value,
        command_source: Option<(&'static str, Value)>) -> Result<MoveReceipt>
    {
        if self.head() != expected
        {
            return Err(Error::Conflict("해석 조건 조회 또는 저장의 기준 개정이 바뀌었습니다."));
        }
        let document = self.read_revision(expected)?;
        let mut payload = prepare(&document, input, pending.command_id)?;
        if let Some((key, source)) = command_source
        {
            payload[key] = source;
        }
        self.commit_design(pending, expected, DesignKind::SolverCondition { insert: true }, &payload, None)
    }

    /// @brief 현재 개정, 저장 조건 또는 실제 결과의 비교를 같은 읽기 진입점에서 제공한다.
    pub(crate) fn solver_conditions(&self, input: &Value) -> Result<Value>
    {
        let data = input.as_object().filter(|fields| fields.contains_key("expected_revision")
            && fields.keys().all(|key| matches!(key.as_str(),"expected_revision" | "condition_id" | "artifact_id" | "configuration_offset")))
            .ok_or(Error::Schema("해석 조건의 조회 필드가 올바르지 않습니다."))?;
        let expected = physical_setup::identity(&input["expected_revision"])?;
        if self.head() != expected
        {
            return Err(Error::Conflict("해석 조건 조회 또는 저장의 기준 개정이 바뀌었습니다."));
        }
        let document = self.read_revision(expected)?;
        let offset = data.get("configuration_offset").map_or(Some(0),Value::as_u64).filter(|&offset| offset <= 100000)
            .ok_or(Error::Schema("한 가지 해석 조건 또는 결과와 유효한 비교 시작 위치를 지정하세요."))? as usize;
        match (data.get("artifact_id"),data.get("condition_id"))
        {
            (Some(result),None) => self.executed_condition(Some(&document), physical_setup::identity(result)?, offset),
            (None,Some(condition)) => self.saved_condition(&document, physical_setup::identity(condition)?, offset),
            (None,None) if !data.contains_key("configuration_offset") => self.list_conditions(&document),
            _ => Err(Error::Schema("한 가지 해석 조건 또는 결과와 유효한 비교 시작 위치를 지정하세요.")),
        }
    }

    fn saved_condition(&self, document: &Value, identity: Uuid, offset: usize) -> Result<Value>
    {
        let mut result = records(document).iter().find(|row| row["id"] == json!(identity)).cloned()
            .ok_or(Error::MissingArtifact("이 프로젝트에 저장한 해석 조건을 찾을 수 없습니다."))?;
        let revision = physical_setup::identity(&result["revision_id"])?;
        result["configuration"] = if self.state.revisions.contains_key(&revision)
        {
            solver_condition_comparison::compare(document, &self.read_revision(revision)?, offset)?
        }
        else
        {
            json!({"items":[],"total":0,"next_offset":null,
                "unavailable":"보존된 결과 개정을 찾을 수 없습니다. 현재 개정으로 대체하지 않습니다."})
        };
        Ok(result)
    }

    fn executed_condition(&self, document: Option<&Value>, identity: Uuid, offset: usize) -> Result<Value>
    {
        let (_,plan) = self.sealed_pcb_result(identity)?;
        let source = &plan["source_semantics"];
        let settings = recorded_settings(&plan["case"]);
        let configuration = document.map_or_else(|| Ok(json!({"items":[],"total":0,"next_offset":null,
            "unavailable":"저장 조건의 입력 개정을 찾을 수 없습니다."})), |document| {
            solver_condition_comparison::compare(document, source, offset)
        })?;
        Ok(json!({"id":identity,"revision_id":source["revision_id"],"settings":settings,
            "design":design_context(source)?,"configuration":configuration}))
    }

    fn list_conditions(&self, document: &Value) -> Result<Value>
    {
        let mut results: Vec<_> = self.state.jobs.values().filter(|job| job.state() == "completed"
            && matches!(job.operation,Operation::SolverRun { .. }))
            .filter_map(|job| job.events.last().and_then(|event| event.get("operation_result")))
            .filter(|operation| operation["profile"] == NATIVE_PCB_PROFILE)
            .map(|operation| json!({"id":operation["artifact_id"],"revision_id":operation["snapshot"]["revision_id"],
                "name":operation["installation_name"].as_str().unwrap_or("PCB 해석"),"snapshot_time":operation["snapshot"]["sealed_at"]}))
            .collect();
        results.sort_by(|left,right| right["snapshot_time"].as_i64().cmp(&left["snapshot_time"].as_i64())
            .then_with(|| right["id"].as_str().cmp(&left["id"].as_str())));
        let mut targets: Vec<_> = rows(&document["ports"]).iter().map(|row| {
            json!({"kind":"port","id":row["id"],"name":row["name"]})
        }).collect();
        let geometry = rows(&document["geometry"]);
        let names = labels(geometry)?;
        for row in geometry.iter().filter(|row| row["kind"] == "via" && row["include_in_em"] == true)
        {
            let id = row["id"].as_str().unwrap_or_default();
            targets.push(json!({"kind":"via","id":id,"name":names.get(id)}));
        }
        let model = physical_setup::model(document)?;
        for row in rows(&model["surfaces"]).iter().filter(|row| row["include_in_em"] == true
            && matches!(row["kind"].as_str(),Some("solder_mask" | "coverlay" | "adhesive" | "bondply" | "coating")))
        {
            let name = row["name"].as_str().unwrap_or_default();
            for (index,opening) in rows(&row["openings"]).iter().enumerate()
            {
                targets.push(json!({"kind":"surface_opening","id":row["id"],"opening_sha256":canonical_hash(opening)?,
                    "name":format!("{name}의 개구 {}",index+1)}));
            }
        }
        let materials: Vec<_> = rows(&document["materials"]).iter().map(|row| json!({"id":row["id"],"name":row["name"]})).collect();
        Ok(json!({"revision_id":document["revision_id"],"design":design_context(document)?,
            "saved":records(document),"results":results,"local_mesh_targets":targets,"junction_materials":materials}))
    }
}


/// @brief 변경되지 않은 수량의 원문을 보존하며 격자 편집 항목만 교체한다.
fn update_grid_settings(settings: &mut serde_json::Map<String, Value>, changes: DesktopGridSettings<'_>)
{
    let quantities = [
        ("grid_mm", changes.grid_mm),
        ("air_padding_mm", changes.air_padding_mm),
        ("curve_tolerance_mm", changes.curve_tolerance_mm),
    ];
    for (field, edited) in quantities
    {
        if settings.get(field).and_then(Value::as_f64) != Some(edited)
        {
            settings.insert(field.to_owned(), json!(edited));
        }
    }
    for (field, value) in [("boundary_conditions", json!(changes.boundary_conditions)),
        ("feature_subdivisions", json!(changes.feature_subdivisions))]
    {
        if value.is_null()
        {
            settings.remove(field);
        }
        else
        {
            settings.insert(field.to_owned(), value);
        }
    }
    let preserve_number = |previous: &Value, value| {
        if previous.as_f64() == Some(value) { previous.clone() } else { json!(value) }
    };
    if let Some(air) = changes.graded_air
    {
        let original = settings.get("mesh_policy").unwrap_or(&Value::Null);
        let policy = json!({"kind":"graded_air","air_cell_mm":preserve_number(&original["air_cell_mm"],air.air_cell_mm),
            "growth_ratio":preserve_number(&original["growth_ratio"],air.growth_ratio)});
        settings.insert("mesh_policy".to_owned(), policy);
    }
    else
    {
        settings.remove("mesh_policy");
    }
    if let Some(plane) = changes.pec_plane
    {
        let original = settings.get("symmetry_plane").unwrap_or(&Value::Null);
        let position = preserve_number(&original["position_mm"], plane.position_mm);
        settings.insert("symmetry_plane".to_owned(), json!({"axis":plane.axis,"position_mm":position,"wall":"PEC"}));
    }
    else
    {
        settings.remove("symmetry_plane");
    }
    if let Some(rules) = changes.local_mesh
    {
        settings.insert("local_mesh".to_owned(), json!(rules));
    }
}

/// @brief 현재 개정의 원래 급전과 설치 조건을 포함한 저장 명령 입력을 만든다.
fn prepare(document: &Value, input: &Value, command: Uuid) -> Result<Value>
{
    name(&input["name"])?;
    super::design_sweep::validate_condition(&input["settings"])?;
    Ok(json!({"record":{"id":command,"name":input["name"],"revision_id":document["revision_id"],
        "settings":input["settings"],"design":design_context(document)?}}))
}

fn name(value: &Value) -> Result<&str>
{
    value.as_str().filter(|name| super::solver_condition_settings::valid_name(name,96))
        .ok_or(Error::Schema("조건 이름은 양끝 공백이나 줄바꿈 없이 입력하세요.").at_field("condition.name"))
}

/// @brief 이름과 ID가 겹치지 않는 명시 조건 목록을 적재 상한 안에서 개정에 기록한다.
pub(super) fn edit(document: &mut Value, payload: &Value, insert: bool) -> Result<(Vec<Uuid>,Value)>
{
    let mut records = records(document).to_vec();
    let field = if insert { "record" } else { "id" };
    let maximum_fields = if insert { 2 } else { 1 };
    if !payload.as_object().is_some_and(|payload| payload.contains_key(field) && payload.len() <= maximum_fields
        && payload.keys().all(|key| key == field || insert && matches!(key.as_str(), "target_source" | "executed_source")))
    {
        return Err(Error::Schema("해석 조건 원명령의 필드가 올바르지 않습니다."));
    }
    let (identity,inverse) = if insert
    {
        let record = &payload["record"];
        let id = physical_setup::identity(&record["id"])?;
        if let Some(source) = payload.get("target_source")
        {
            target_frequency::verify_adoption(document, record, source)?;
        }
        if let Some(source) = payload.get("executed_source")
        {
            historical::verify_adoption(document, record, source)?;
        }
        records.push(record.clone());
        (id,json!({"type":REMOVE,"payload":{"id":id}}))
    }
    else
    {
        let id = physical_setup::identity(&payload["id"])?;
        let index = records.iter().position(|row| row["id"] == json!(id))
            .ok_or(Error::Conflict("삭제할 해석 조건을 찾지 못했습니다.").at_field("condition.id"))?;
        let previous = records.remove(index);
        (id,json!({"type":INSERT,"payload":{"record":previous}}))
    };
    let extensions = document["extensions"].as_object_mut().ok_or(Error::Schema("프로젝트 확장 원본이 필요합니다."))?;
    if records.is_empty()
    {
        extensions.remove(KEY);
    }
    else
    {
        let library = json!({"profile":PROFILE,"records":records});
        validate_library(&library)?;
        extensions.insert(KEY.to_owned(),library);
    }
    Ok((vec![identity],inverse))
}

fn validate_library(library: &Value) -> Result<()>
{
    let records = rows(&library["records"]);
    if records.len() > 32 || canonical_bytes(library)?.len() > 32 * 1024
    {
        return Err(Error::Resource("프로젝트마다 최대 32개와 총 32 KiB까지 해석 조건을 저장할 수 있습니다.").at_field(KEY));
    }
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    for row in records
    {
        if !row.as_object().is_some_and(|record| record.len() == 5
            && ["id","name","revision_id","settings","design"].iter().all(|key| record.contains_key(*key)))
        {
            return Err(Error::Schema("봉인한 해석 조건의 필드가 올바르지 않습니다.").at_field(KEY));
        }
        let id = physical_setup::identity(&row["id"])?;
        let name = name(&row["name"])?;
        if !ids.insert(id) || !names.insert(name.case_fold().collect::<String>())
        {
            return Err(Error::Conflict("같은 이름의 해석 조건이 있습니다. 다른 이름을 입력하세요.").at_field("condition.name"));
        }
        physical_setup::identity(&row["revision_id"])?;
        super::design_sweep::validate_condition(&row["settings"])?;
        let design = &row["design"];
        if !design.as_object().is_some_and(|design| design.len() == 4)
            || ["ports","installation"].into_iter().any(|kind| {
                !design[format!("{kind}_label")].as_str().is_some_and(|name| !name.trim().is_empty() && name.chars().count() <= 256)
                || !design[format!("{kind}_sha256")].as_str().is_some_and(valid_digest)
            })
        {
            return Err(Error::Schema("봉인한 해석 구성의 표시 이름 또는 SHA-256이 올바르지 않습니다.").at_field(KEY));
        }
    }
    Ok(())
}

pub(super) fn recorded_settings(case: &Value) -> &Value
{
    case.get("public_settings").unwrap_or(&case["settings"])
}

pub(super) fn records(document: &Value) -> &[Value]
{
    rows(&document["extensions"][KEY]["records"])
}

/// @brief 급전 평가 저항과 활성 설치 구성을 출처와 해시로 묶는다.
pub(super) fn design_context(document: &Value) -> Result<Value>
{
    let model = physical_setup::model(document)?;
    let active = &model["active_scenario_id"];
    let scenario = rows(&model["scenarios"]).iter().find(|row| &row["id"] == active);
    let installation_label = scenario.and_then(|row| row["name"].as_str()).unwrap_or("기판 단독").chars().take(256).collect::<String>();
    let surfaces: Vec<_> = rows(&model["surfaces"]).iter().filter(|row| row["include_in_em"] == true).collect();
    let parts: Vec<_> = rows(&model["parts"]).iter().filter(|row| &row["scenario_id"] == active && row["include_in_em"] == true).collect();
    let installation_sha256 = canonical_hash(&json!({"scenario":active,"surfaces":surfaces,"parts":parts}))?;
    let ports = rows(&document["ports"]);
    let mut labels = Vec::with_capacity(ports.len());
    let mut resistances = Vec::with_capacity(ports.len());
    for row in ports
    {
        let resistance = scalar(document,&row["resistance"],"impedance")?;
        let value = resistance.map_or_else(|| "저항 미정".to_owned(), |value| format!("{} ohm",display_significant_number(value,12)));
        let name = row["name"].as_str().unwrap_or_default();
        let plane = row["reference_plane"].as_str().unwrap_or("None");
        resistances.push(resistance);
        labels.push(format!("{name} / {value} / {plane}"));
    }
    let ports_label = if labels.is_empty() {"급전 미정".to_owned()} else {labels.join(", ").chars().take(256).collect()};
    let ports_sha256 = canonical_hash(&json!({"ports":ports,"resistance_ohm":resistances}))?;
    Ok(json!({"ports_label":ports_label,"ports_sha256":ports_sha256,
        "installation_label":installation_label,"installation_sha256":installation_sha256}))
}
