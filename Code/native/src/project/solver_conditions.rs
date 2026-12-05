//! @brief 현재 개정의 저장 해석 조건과 실행이 봉인한 원래 조건을 공개한다.

use super::{Operation, Project, canvas_scene::labels, design_validation::scalar,
    result_conditions::display_significant_number, solver_condition_comparison};
use crate::{Error, Result, canonical_hash, physical_setup, solver::NATIVE_PCB_PROFILE};
use serde_json::{Value, json};
use uuid::Uuid;

pub(crate) const PROFILE: &str = "rfad.solver-conditions/0.1";
pub(crate) const READ: &str = "solver.conditions";
const KEY: &str = "rfad.solver-conditions";

pub(super) fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

impl Project
{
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
            (Some(result),None) => self.executed_condition(&document, physical_setup::identity(result)?, offset),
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

    fn executed_condition(&self, document: &Value, identity: Uuid, offset: usize) -> Result<Value>
    {
        let job = self.completed_solver_job(identity)?;
        let operation = job.events.last().and_then(|event| event.get("operation_result"))
            .filter(|operation| operation["profile"] == NATIVE_PCB_PROFILE)
            .ok_or(Error::MissingArtifact("이 프로젝트의 사용자 PCB 해석 결과를 찾지 못했습니다."))?;
        let Operation::SolverRun {prepared_plan,..} = &job.operation else
        {
            return Err(Error::Integrity("결과의 준비 계획 참조가 없습니다."));
        };
        let prepared = self.read_solver_artifact(prepared_plan)?;
        let plan = self.read_solver_artifact(&prepared["analysis_plan"])?;
        let snapshot = &operation["snapshot"];
        let source = self.frozen_source(snapshot)?;
        if plan["plan_id"] != prepared["analysis_plan"]["plan_id"] || plan["analysis_profile"] != NATIVE_PCB_PROFILE
            || prepared["snapshot"] != *snapshot || plan["snapshot"] != *snapshot || plan["source_semantics"] != source
            || !plan["case"]["settings"].is_object()
        {
            return Err(Error::Integrity("결과와 원래 해석 계획의 개정 또는 해시가 다릅니다."));
        }
        Ok(json!({"id":identity,"revision_id":source["revision_id"],"settings":plan["case"]["settings"],
            "design":design_context(&source)?,"configuration":solver_condition_comparison::compare(document,&source,offset)?}))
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
