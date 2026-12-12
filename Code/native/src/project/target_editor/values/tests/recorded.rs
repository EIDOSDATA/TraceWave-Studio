//! @brief 보존한 436 검수 사본에서 미적용 목표의 정정과 과거 결과를 함께 대조한다.

use super::{assert_unit_error, field};
use crate::project::recorded_fixture::open_copy;
use crate::{HistoryRequest, Project};
use serde_json::json;
use std::fs;
use uuid::Uuid;

/// @brief 승인된 변경을 사본에서 되돌린 뒤 같은 잘못된 입력과 정정 사유로 목표 원문을 재구성한다.
#[test]
#[ignore = "436 미적용 목표 승인 사본이 필요합니다."]
fn approved_target_correction_retains_all_targets_and_solver_samples()
{
    let root = tempfile::tempdir().unwrap();
    let mut project = open_copy(
        "TRACEWAVE_UI01_DIRTY", root.path(), "Rust",
        "73d88f514d420cb52bbb6e84359242a346ba11d338f489dc0fe575299a36c989",
    );
    let path = root.path().join("Rust");
    let original_id = Uuid::parse_str("56f7f6aa-ba6c-490a-9169-fc8694c8186f").unwrap();
    let approved_id = Uuid::parse_str("2c56fbdb-f28b-44cc-be45-8a6ef8090300").unwrap();
    let target = Uuid::parse_str("119923d8-101b-4477-9733-619008bb7d6f").unwrap();
    let artifact = Uuid::parse_str("25ebf92e-a091-4616-94ce-642b3bde1d3c").unwrap();
    let original = project.read_revision(original_id).unwrap();
    let approved = project.read_revision(approved_id).unwrap();
    let samples = project.solver_samples(artifact).unwrap();
    assert_eq!(project.saved_revision(), approved_id);
    assert_eq!(approved["targets"][0]["id"], json!(target));
    assert_eq!(approved["targets"][0]["criteria"][0]["limit"]["value"].as_f64(), Some(-10.0));
    let undo = project.undo(&HistoryRequest
    {
        request_key: Uuid::new_v4(),
        command_id: Uuid::new_v4(),
        expected_revision: approved_id,
    }).unwrap();
    let base = undo.new_revision;
    project.save(base).unwrap();
    let saved = project.desktop_saved_target(Some(target)).unwrap();
    assert_eq!(field(&saved, "criteria.s11_db.mode"), "absent");
    let state = path.join("state.json");
    let before = fs::read(&state).unwrap();
    let command = Uuid::new_v4();
    let reason = "목표 한계 입력 검수";
    let mut draft = json!({"criteria.s11_db.mode":"value", "criteria.s11_db.value":"숫자 아님"});
    let error = project.apply_desktop_target_edit(base, target, command, &draft, reason).unwrap_err();
    assert_unit_error(error, "criteria.s11_db.value");
    assert_eq!(fs::read(&state).unwrap(), before);
    assert_eq!(project.desktop_saved_target(Some(target)).unwrap(), saved);

    draft["criteria.s11_db.value"] = json!("-10");
    project.apply_desktop_target_edit(base, target, command, &draft, reason).unwrap();
    let corrected = project.head();
    project.save(corrected).unwrap();
    drop(project);
    let project = Project::open(&path).unwrap();
    assert_eq!(project.head(), corrected);
    assert_eq!(project.saved_revision(), corrected);
    let actual = project.read_revision(corrected).unwrap();
    let mut expected = approved["targets"].clone();
    assert_ne!(expected[0]["revision_id"], actual["targets"][0]["revision_id"]);
    expected[0]["revision_id"] = actual["targets"][0]["revision_id"].clone();
    assert_eq!(actual["targets"], expected);
    assert_eq!(project.read_revision(original_id).unwrap(), original);
    assert_eq!(project.read_revision(approved_id).unwrap(), approved);
    assert_eq!(project.solver_samples(artifact).unwrap(), samples);
}
