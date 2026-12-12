//! @brief 설계 규칙 시험이 공유하는 저장 기판과 독립 목표를 구성한다.

mod board;
mod connections;
mod integrated;
mod manufacturing;
mod parameters;
mod process_conditions;

use crate::Project;
use serde_json::{Value, json};
use std::path::Path;
use uuid::Uuid;

/// @brief 이전 S11 자료와 사용자 입력을 포함한 고정 사본이다.
fn initial() -> Value
{
    serde_json::from_slice(include_bytes!("../../../tests/fixtures/initial.json")).unwrap()
}

/// @brief 실제 목표 편집 경로로 프리셋을 추가하고 저장한다.
fn with_target(path: &Path, document: &Value) -> (Project, Uuid)
{
    let mut project = Project::create(path, document).unwrap();
    let receipt = project.create_desktop_target(project.head(), Uuid::new_v4(),
        Some("lorawan-eu868/0.1"), &json!({}), "검사용 독립 목표").unwrap();
    let target = serde_json::from_value(receipt["target_id"].clone()).unwrap();
    project.save(project.head()).unwrap();
    (project, target)
}

/// @brief 현재 저장 개정의 조건을 저장하고 새 개정 ID를 돌려준다.
fn set_limits(project: &mut Project, target: Uuid, changes: Value) -> Uuid
{
    let receipt = project.apply_desktop_target_constraints(project.saved_revision(), target, Uuid::new_v4(),
        &changes, "기판 한계 검토").unwrap();
    project.save(receipt.new_revision).unwrap();
    receipt.new_revision
}

/// @brief 같은 검사 분류에서 대상과 일치하는 행만 선택한다.
fn check<'a>(report: &'a Value, rule: &str, ids: Value) -> &'a Value
{
    report["checks"].as_array().unwrap().iter().find(|row|
    {
        row["rule"] == rule && row["object_ids"] == ids
    }).unwrap()
}
