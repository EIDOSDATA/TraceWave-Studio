//! @brief 빈 저장 개정의 고정 PEC 계획과 결정적으로 다시 생성하는 준비 입력이다.

use std::path::Path;

use serde_json::{Value, json};
use uuid::Uuid;

use super::{FixedDipole, PROFILE};
use crate::solver::plans::{NATIVE_RUNTIME_PROFILE, PreparedInputs, native_runtime_identity};
use crate::{Error, Result, canonical_bytes, canonical_hash};

const PLAN_SCHEMA: &str = "rfad.analysis-plan/0.1";
pub(super) const MAX_SECONDS: u64 = 300;
pub(super) const OUTPUT_BYTES: u64 = 128 * 1024 * 1024;
const MEMORY_BYTES: u64 = 1024 * 1024 * 1024;

/// @brief 현재 저장한 빈 프로젝트와 실제 엔진 파일을 함께 계획에 봉인한다.
pub(crate) fn make_plan(snapshot: Value, source: Value, settings: Value, engine: &Path) -> Result<Value>
{
    let project = validate_source(&source, &snapshot)?;
    let dipole = FixedDipole::from_settings(project, &settings)?;
    let runtime = native_runtime_identity(engine, true)?;
    let mut plan = payload(snapshot, source, &dipole, runtime);
    plan["plan_id"] = json!(Uuid::new_v4());
    if canonical_bytes(&plan)?.len() > 256 * 1024
    {
        return Err(Error::Resource("고정 PEC 분석 계획의 크기가 256 KiB를 초과했습니다."));
    }
    Ok(plan)
}

/// @brief 해석기 설치 없이도 저장 계획을 검증하고 동일한 네이티브 XML을 재생성한다.
pub(crate) fn prepare_plan(plan: &Value) -> Result<PreparedInputs>
{
    let dipole = validated_fixture(plan)?;
    Ok(PreparedInputs { xml: vec![dipole.openems_xml()], mesh_statistics: dipole.mesh_statistics() })
}

/// @brief 보존한 사례의 치수·격자·급전 조건을 저장 스냅샷으로 다시 대조한다.
pub(super) fn validated_fixture(plan: &Value) -> Result<FixedDipole>
{
    let project = validate_source(&plan["source_semantics"], &plan["snapshot"])?;
    let dipole = FixedDipole::from_settings(project, &json!({
        "case": plan["case"]["reference_case"],
        "grid_mm": plan["case"]["mesh"]["interior_grid_mm"]
    }))?;
    let runtime = &plan["runtime_identity"];
    if runtime["runtime_profile"] != NATIVE_RUNTIME_PROFILE
        || ["engine_sha256", "nf2ff_sha256"].into_iter().any(|name|
            runtime[name].as_str().is_none_or(|hash| hash.len() != 64
                || !hash.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))))
    {
        return Err(Error::Integrity("고정 PEC 계획에 실행기와 NF2FF의 봉인 해시가 필요합니다."));
    }
    let mut expected = payload(plan["snapshot"].clone(), plan["source_semantics"].clone(), &dipole, runtime.clone());
    let id: Uuid = serde_json::from_value(plan["plan_id"].clone())?;
    if [plan["snapshot"]["snapshot_id"].clone(), json!(project), plan["snapshot"]["revision_id"].clone()].contains(&json!(id))
    {
        return Err(Error::Integrity("고정 PEC 계획과 스냅샷의 식별자가 겹칩니다."));
    }
    expected["plan_id"] = json!(id);
    if canonical_bytes(plan)? != canonical_bytes(&expected)?
    {
        return Err(Error::Integrity("고정 PEC의 격자 또는 보존 계획이 검토한 조건과 다릅니다."));
    }
    Ok(dipole)
}

/// @brief 일반 설계를 암묵적으로 소비하지 않도록 봉인 원본과 빈 항등 좌표계 조건을 검사한다.
pub(crate) fn validate_source(source: &Value, snapshot: &Value) -> Result<Uuid>
{
    let source_fields = source.as_object().ok_or(Error::Schema("고정 PEC의 프로젝트 원본이 필요합니다."))?;
    for key in ["project_id", "revision_id", "schema_version"]
    {
        if source[key] != snapshot[key]
        {
            return Err(Error::Integrity("고정 PEC 스냅샷과 저장 개정의 식별자 또는 버전이 다릅니다."));
        }
    }
    if snapshot["content_hash"] != canonical_hash(source)?
    {
        return Err(Error::Integrity("고정 PEC 스냅샷의 내용 해시가 저장 원본과 다릅니다."));
    }
    for (key, value) in source_fields
    {
        let empty = match key.as_str()
        {
            "schema_version" | "project_id" | "revision_id" | "parent_revision_ids" | "metadata" | "frames" => true,
            "board" => value.is_null(),
            _ => value.as_object().is_some_and(|value| value.is_empty())
                || value.as_array().is_some_and(Vec::is_empty),
        };
        if !empty
        {
            return Err(Error::Unsupported("고정 PEC 참조 해석에는 설계 데이터가 없는 별도 프로젝트가 필요합니다."));
        }
    }
    let frames = source["frames"].as_object().filter(|frames| !frames.is_empty())
        .ok_or(Error::Schema("고정 PEC 원본에 좌표계가 필요합니다."))?;
    for frame in frames.values()
    {
        let identity = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        if frame["handedness"] != "right"
            || frame["rotation"].as_array().is_none_or(|rows| rows.len() != 3)
            || !identity.iter().enumerate().all(|(index, row)| same_numbers(&frame["rotation"][index], row))
            || !same_numbers(&frame["translation_si"], &[0.0; 3])
        {
            return Err(Error::Unsupported("참조 해석은 항등 오른손 좌표계만 사용합니다."));
        }
    }
    Ok(serde_json::from_value(source["project_id"].clone())?)
}

/// @brief 정수와 실수 JSON에서 동일한 물리 좌표를 판별한다.
fn same_numbers(value: &Value, expected: &[f64]) -> bool
{
    value.as_array().is_some_and(|row| row.len() == expected.len()
        && row.iter().zip(expected).all(|(value, expected)| value.as_f64() == Some(*expected)))
}

/// @brief RC10의 결과를 보지 않고 고정한 합성 범위와 물리 검증 상태를 보존한다.
pub(super) fn scope() -> Value
{
    json!({"kind": "explicit_synthetic_reference", "case": super::CASE,
        "native_model": "PEC 60 mm dipole, radius 1 mm, 1 mm ideal lumped gap in vacuum",
        "oracle_scope": "finite_radius_native_geometry_differs_from_ideal_thin_exact_half_wave_pattern",
        "user_pcb": false, "manufacturing": null, "measurement": null, "physics_validated": false})
}

/// @brief 고정 PEC 계획의 공학 조건, 산출물 종류와 실행 상한을 만든다.
fn payload(snapshot: Value, source: Value, dipole: &FixedDipole, runtime: Value) -> Value
{
    let count = dipole.lines_mm.len();
    let cells = [count - 1; 3];
    let points = count.pow(3);
    json!({
        "schema": PLAN_SCHEMA, "analysis_profile": PROFILE, "runtime_profile": NATIVE_RUNTIME_PROFILE,
        "snapshot": snapshot, "source_semantics": source, "runtime_identity": runtime,
        "case": dipole.fixture(), "normalization": FixedDipole::normalization(),
        "model_report": {"scope": "explicit_reference_case", "reference_scope": scope(),
            "user_geometry_consumed": false, "user_materials_consumed": false,
            "source_project_required": "empty_reference_project", "physical_validation_state": "not_evaluated"},
        "resource_estimate": {"kind": "initial_estimate_not_actual_mesh", "estimated_cells_xyz": cells,
            "estimated_cell_count": (count - 1).pow(3), "estimated_grid_points": points,
            "estimated_memory_bytes": 64 * 1024 * 1024 + points * 128,
            "memory_estimate_basis": "64_MiB_process_allowance_plus_128_bytes_per_point_not_measured",
            "max_grid_points": 1_500_000, "max_wall_time_seconds": MAX_SECONDS as f64,
            "max_output_bytes": OUTPUT_BYTES, "max_artifact_bytes": 64 * 1024 * 1024,
            "max_memory_bytes": MEMORY_BYTES, "num_threads": 2},
        "outputs": ["preparation_manifest", "native_input", "raw_solver", "s_parameters", "radiation", "result_metadata"],
        "assumptions": [
            "고정 PEC/진공과 60 mm 길이/1 mm 반경/1 mm 이상 급전 간극은 합성 참조 정의다.",
            "유한 반경 다이폴은 이상적인 무한히 가는 정확한 반파장 다이폴과 같은 물리 형상이 아니다.",
            "세 격자에서 PML 물리 계면과 형상/급전/NF2FF 좌표를 고정한다.",
            "준비와 계산 종료를 독립 참조 일치, 일반 수렴, 제작 또는 실측 합격으로 표시하지 않는다."
        ],
        "validation_policy": {"scope": "reference_evidence_assessed_in_separate_immutable_report",
            "energy_decay_required": true, "timesteps_exhausted_is_converged": false,
            "manufacturing_validated": false, "measurement_validated": false}
    })
}
