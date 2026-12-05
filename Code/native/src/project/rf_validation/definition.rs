//! @brief 제한된 RF 캠페인의 사례·예산·판정 조건과 원본 식별자를 미리 고정한다.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::canonical::sha256;
use crate::rf_reference::{DIPOLE_DIRECTIVITY, DIPOLE_SOURCE, EFFICIENCY_ERROR, MAXIMUM_PATTERN_ERROR,
    RELATIVE_DIRECTIVITY_ERROR, SHEET_SOURCE};
use crate::solver::{native_runtime_identity, reference_fixture, validate_reference_source};
use crate::{Result, canonical_hash};

pub(super) const PROFILE: &str = "rfad.rf-validation/0.1";
const MIB: u64 = 1024 * 1024;
pub(super) const CPU_SECONDS: u64 = 300;
pub(super) const AUXILIARY_SECONDS: u64 = 120;

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
pub(super) struct Usage
{
    pub native_solves: u64,
    pub worker_calls: u64,
    pub analysis_seconds: u64,
    pub worker_reserved_seconds: u64,
    pub disk_bytes: u64,
}

pub(super) const LIMIT: Usage = Usage {
    native_solves: 9, worker_calls: 27, analysis_seconds: 4500, worker_reserved_seconds: 8280, disk_bytes: 8 * 1024 * MIB,
};
pub(super) const WALL_SECONDS: u64 = 10800;

/// @brief 판정 보고서와 준비 입력의 구현 원문을 같은 검토 해시에 포함한다.
pub(super) fn assessment_engine() -> Result<Value>
{
    let sources: [(&str, &[u8]); 4] = [
        ("native/src/project/rf_validation/definition.rs", include_bytes!("definition.rs")),
        ("native/src/project/rf_validation/assessment.rs", include_bytes!("assessment.rs")),
        ("native/src/rf_reference.rs", include_bytes!("../../rf_reference.rs")),
        ("native/src/solver/reference/result.rs", include_bytes!("../../solver/reference/result.rs"))
    ];
    let files: Vec<_> = sources.into_iter().map(|(path, bytes)| json!({
        "path": path, "sha256": sha256(bytes), "bytes": bytes.len()
    })).collect();
    Ok(json!({"profile": "rfad.rf-assessment-source/0.1", "files": files, "sha256": canonical_hash(&json!(files))?}))
}

/// @brief 검토한 원본과 엔진의 존재 여부를 보존하고 고정 사례 9개를 계산 전에 제공한다.
pub(super) fn workflow(source: &Value, snapshot: &Value, name: &str, engine: Option<&Path>) -> Result<Value>
{
    let project = validate_reference_source(source, snapshot)?;
    let identity = engine.map(|file| native_runtime_identity(file, true)).transpose()?;
    let mut cases = Vec::with_capacity(9);
    for (index, grid) in [3.0, 2.5, 2.0].into_iter().enumerate()
    {
        let level = index + 1;
        let settings = json!({"case": "pec-dipole-nf2ff", "grid_mm": grid});
        let fixture = reference_fixture(project, &settings)?;
        cases.push(json!({
            "case_id": format!("dipole-{level}"), "name": format!("PEC 다이폴 / 격자 수준 {level}"),
            "group": "dipole", "axis": "interior_grid_mm", "level": level, "grid_mm": grid,
            "blocked_reason": null, "settings": settings, "fixture": fixture, "fixture_hash": canonical_hash(&fixture)?,
            "analysis_seconds": CPU_SECONDS
        }));
    }
    cases.extend(blocked("sheet", "평면 도체 독립 참조", "native_excitation_and_boundary_contract_unresolved",
        "planned_grid_mm", [json!(1.0), json!(0.75), json!(0.5)], CPU_SECONDS));
    cases.extend(blocked("finite_feed", "유한 급전 손실", "finite_feed_cross_section_and_terminal_contract_unresolved",
        "planned_refinement", [json!(4), json!(5), json!(6)], 900));
    let mut budget = serde_json::to_value(LIMIT)?;
    budget["wall_seconds"] = json!(WALL_SECONDS);
    budget["case_output_bytes"] = json!(128 * MIB);
    budget["artifact_bytes"] = json!(64 * MIB);
    budget["memory_estimate_bytes"] = json!(1024 * MIB);
    Ok(json!({"schema": PROFILE, "name": name, "project_id": project, "revision_id": source["revision_id"],
        "project_hash": snapshot["content_hash"], "runtime_identity": identity, "assessment_engine": assessment_engine()?,
        "cases": cases, "budget": budget,
        "assumptions": [
            "합성 PEC/진공 참조이며 사용자의 PCB 형상이나 제조사 물성을 소비하지 않습니다.",
            "실행하지 않은 경계/종료조건 축과 제작/실측 조건은 미확립으로 유지합니다.",
            "준비, 계산 종료, 독립 모델 비교, 수렴, 실측 검증은 별도 상태입니다.",
            "원래 결과의 판정을 바꾸지 않고 별도 불변 보고서에 이번 비교를 기록합니다.",
            "예산은 캠페인 누적 상한입니다. 차단 사례의 예약을 다른 계산으로 전용하지 않습니다."
        ],
        "limitations": [
            "RO4350B 국부 방사 도체 손실 변화 2.788446%는 초기 2% 기준 미확립입니다.",
            "GHz PTH의 독립 물리 정확도는 미확립입니다. 저전도도 산술 검증과 구분합니다.",
            "총 전력 수지와 실행 종료를 개별 손실 또는 실측 정확도 합격으로 확대하지 않습니다.",
            "유한 급전의 단면/단자/도체 우선순위가 미정이므로 새 치수를 임의로 입력하지 않습니다.",
            "메모리는 추정 상한이며 OS 강제 한도가 아닙니다. 작업 슬롯은 동일 workspace 안에서 공유합니다."
        ],
        "source_refs": [DIPOLE_SOURCE, SHEET_SOURCE, "RO4350B 기존 N8: 2.788446% / 초기 국부 손실 기준 2%",
            "RFAD-D0-3.4 / VT-011 / VT-030"],
        "criteria": {"dipole": {"maximum_pattern_error": MAXIMUM_PATTERN_ERROR,
                "relative_directivity_error": RELATIVE_DIRECTIVITY_ERROR, "efficiency_error": EFFICIENCY_ERROR},
            "reference_directivity": DIPOLE_DIRECTIVITY, "dipole_scope": "기존 이상 반파장 비교 초도 기준. 유한 반경 형상의 정확해가 아님.",
            "mesh_relative_change_acceptance": null, "mesh_policy": "세 격자의 변화량만 기록. 새 합격 한계를 사후 설정하지 않음.",
            "ro4350b_local_loss_relative_limit": 0.02, "loss_absolute_floor": 1e-5, "total_power_balance_limit": 0.03},
        "manufacturing": null, "measurement": null, "finite_feed_cross_section": null,
        "automatic_retry": false, "native_concurrency": 1, "phase_order": ["plan", "prepare", "solve", "postprocess"]
    }))
}

/// @brief 경계와 단자 조건을 확정해야 하는 사례를 실행과 별도로 기록한다.
fn blocked(group: &str, title: &str, reason: &str, axis: &str, levels: [Value; 3], timeout: u64) -> Vec<Value>
{
    levels.into_iter().enumerate().map(|(index, value)|
    {
        let level = index + 1;
        let grid = if group == "sheet" { value.clone() } else { Value::Null };
        json!({"case_id": format!("{group}-{level}"), "name": format!("{title} / 수준 {level}"),
            "group": group, "axis": axis, "level": level, "grid_mm": grid, "planned_level": value,
            "blocked_reason": reason, "settings": null, "fixture": null, "fixture_hash": null,
            "analysis_seconds": timeout})
    }).collect()
}
