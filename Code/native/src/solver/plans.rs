//! @brief 고정 PCB 스냅샷에서 네이티브 분석 계획과 각 포트의 여기 입력을 결정한다.

use super::{NativeCase, RAW_LIMIT, pcb, radiation, reference};
use crate::canonical::sha256;
use crate::project::read_limited;
use crate::{Error, Result, canonical_bytes, canonical_hash};
use serde_json::{Value, json};
use std::path::Path;
use uuid::Uuid;

mod grid_xml;

pub(crate) const NATIVE_PCB_PROFILE: &str = pcb::SETTINGS_SCHEMA;
pub(crate) const NATIVE_RUNTIME_PROFILE: &str = "tracewave.openems.native/0.1";
pub(crate) const OPENEMS_VERSION: &str = "0.37.0";
pub(crate) const CSXCAD_VERSION: &str = "0.7.0";
const PLAN_BYTES: usize = 256 * 1024;
pub(crate) const MAX_RUN_SECONDS: u64 = 240;

/// @brief 구성된 공식 네이티브 프로그램의 바이트를 고정한다.
pub(crate) fn solver_digest(executable: &Path) -> Result<String>
{
    Ok(sha256(&read_limited(executable, RAW_LIMIT)?))
}

/// @brief 검토와 실제 계획이 같은 openEMS 및 필요한 NF2FF 파일을 고정한다.
pub(crate) fn native_runtime_identity(executable: &Path, radiation: bool) -> Result<Value>
{
    let mut identity = json!({"runtime_profile":NATIVE_RUNTIME_PROFILE,"engine":"openEMS","openems_version":OPENEMS_VERSION,
        "csxcad_version":CSXCAD_VERSION,"engine_sha256":solver_digest(executable)?});
    if radiation
    {
        identity["nf2ff_sha256"] = json!(solver_digest(&radiation::executable(executable)?)?);
    }
    Ok(identity)
}

/// @brief 결정한 격자와 원본 PCB를 포함한 불변 계획을 만든다.
pub(crate) fn make_native_plan(snapshot: Value, source: Value, settings: Value, executable: &Path) -> Result<Value>
{
    let (case, projection) = project_case(&source, &settings, true)?;
    let lines = case.mesh_mm.each_ref().map(Vec::len);
    let cells: usize = lines.into_iter().map(|size| size - 1).product();
    let mesh_profile = if projection.get("auto_mesh").is_some()
    {
        "automatic_rectilinear"
    }
    else
    {
        "fixed_rectilinear"
    };
    let mut result = json!({
        "schema":"rfad.analysis-plan/0.1","analysis_profile":NATIVE_PCB_PROFILE,"runtime_profile":NATIVE_RUNTIME_PROFILE,
        "plan_id":Uuid::new_v4(),"snapshot":snapshot,"source_semantics":source,
        "runtime_identity":native_runtime_identity(executable,case.radiation.is_some())?,
        "case":{"settings":settings,"native":serde_json::to_value(&case)?,"projection":projection},
        "model_report":{"conductor_model":projection["conductor_model"],"mesh_profile":mesh_profile,"boundaries":case.boundaries(),
            "port_ids":case.ports.iter().map(|port| port.id).collect::<Vec<_>>(),
            "port_resistance_ohm":case.ports.iter().map(|port| port.resistance_ohm).collect::<Vec<_>>(),
            "frequency_hz":case.frequency_hz,"physical_validation":false},
        "resource_estimate":{"grid_line_counts":lines,"cells":cells,"max_wall_time_seconds":MAX_RUN_SECONDS,
            "threads":2,"port_excitations":case.ports.len()},
    });
    if projection["conductor_model"] == "conducting_sheet"
    {
        result["model_report"]["yee_connectivity_checked"] = json!(true);
    }
    if canonical_bytes(&result)?.len() > PLAN_BYTES
    {
        return Err(Error::Resource("네이티브 분석 계획의 크기가 256 KiB를 초과했습니다."));
    }
    Ok(result)
}

/// @brief 준비와 읽기 전용 검토가 사용자가 요청한 원본 설정을 같은 사례에 보관한다.
pub(crate) fn make_public_pcb_plan(snapshot: Value, source: Value, settings: Value, public: &Value, executable: &Path) -> Result<Value>
{
    let mut plan = make_native_plan(snapshot, source, settings, executable)?;
    plan["case"]["public_settings"] = public.clone();
    if canonical_bytes(&plan)?.len() > PLAN_BYTES
    {
        return Err(Error::Resource("네이티브 분석 계획의 크기가 256 KiB를 초과했습니다."));
    }
    Ok(plan)
}

pub(crate) struct PreparedInputs
{
    pub xml: Vec<String>,
    pub mesh_statistics: Value,
}

/// @brief 고정 원본으로 계획을 다시 투영하고 포트마다 CSXCAD 입력을 만든다.
/// @details 예전 계획의 입력을 보존하고 연결 검사 표시가 있는 계획은 검사를 반복한다.
pub(crate) fn prepare_native_plan(plan: &Value) -> Result<PreparedInputs>
{
    if plan["analysis_profile"] == reference::PROFILE
    {
        return reference::prepare_plan(plan);
    }
    if plan["schema"] != "rfad.analysis-plan/0.1" || plan["analysis_profile"] != NATIVE_PCB_PROFILE
        || plan["runtime_profile"] != NATIVE_RUNTIME_PROFILE
        || plan["snapshot"]["content_hash"] != canonical_hash(&plan["source_semantics"])?
    {
        return Err(Error::Integrity("네이티브 분석 계획의 스냅샷 또는 프로파일이 다릅니다."));
    }
    let audit_sheet = plan["model_report"]["yee_connectivity_checked"] == true;
    let (case, projection) = project_case(&plan["source_semantics"], &plan["case"]["settings"], audit_sheet)?;
    if serde_json::to_value(&case)? != plan["case"]["native"] || projection != plan["case"]["projection"]
    {
        return Err(Error::Integrity("다시 투영한 사례가 봉인한 격자 및 재료와 다릅니다."));
    }
    let lines = case.mesh_mm.each_ref().map(Vec::len);
    let cells = lines.map(|count| count - 1);
    let recording = case.resolve_fields()?;
    let surface = case.resolve_radiation()?;
    let mut xml = Vec::with_capacity(case.ports.len());
    for port in 0..case.ports.len()
    {
        let input = case.xml(port, recording.as_ref(), surface.as_ref());
        grid_xml::verify(&input, &case.mesh_mm, case.boundaries())?;
        xml.push(input);
    }
    let mut mesh_statistics = json!({"grid_line_counts":lines,"cells_by_axis":cells,"cells":cells.into_iter().product::<usize>(),
        "unit":"mm","port_excitations":case.ports.len(),"max_timesteps":case.timesteps});
    if let Some(rules) = projection["auto_mesh"].get("local_mesh")
    {
        mesh_statistics["local_mesh_report"] = rules.clone();
    }
    Ok(PreparedInputs {xml,mesh_statistics})
}

/// @brief 실제 격자와 필드·방사 기록을 고정 입력에서 같은 투영기로 검토한다.
pub(crate) fn checked_pcb_mesh(source: &Value, settings: &Value, audit_sheet: bool) -> Result<[Vec<f64>;3]>
{
    let (case,_) = project_case(source,settings,audit_sheet)?;
    case.resolve_fields()?;
    case.resolve_radiation()?;
    Ok(case.mesh_mm)
}

fn project_case(source: &Value, settings: &Value, audit_sheet: bool) -> Result<(NativeCase, Value)>
{
    if settings["schema"] != NATIVE_PCB_PROFILE
    {
        return Err(Error::Version("네이티브 PCB 해석 설정의 버전이 다릅니다."));
    }
    let (case, projection) = pcb::project(source, settings.clone(), audit_sheet)?;
    case.validate()?;
    Ok((case, projection))
}
