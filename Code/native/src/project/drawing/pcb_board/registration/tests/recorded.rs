//! @brief 438 승인 사본의 기판 제조층, 드릴과 KiCad·CAM 등록 원본을 다시 검수한다.

use crate::project::recorded_fixture::open_copy;
use crate::{Error, Project};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use uuid::Uuid;

const BOTTOM: &str = "358324a4-f1b0-5295-bb77-b21e2f73a1c5";
const TOP: &str = "6124a63f-c13c-5429-abdd-fcca316edaf0";
const MASK: &str = "285e8a77-b42e-5b21-9725-dec828bf19c8";

/// @brief 원본 상태 해시를 대조한 뒤 임시 경로에 복사한 프로젝트만 연다.
fn recording(base: &Path) -> Project
{
    open_copy("TRACEWAVE_S50_PCB", base, "Project",
        "323a4f40ea0dbc59aca1b0b81e961f244a97cfebcdabcacd4199c1fdd3aa89ce")
}

/// @brief 미리보기 층만 바꿀 때는 검토 해시가 유지되고 게시 층 순서를 바꾸면 달라진다.
#[test]
#[ignore = "TRACEWAVE_S50_PCB에 438의 PCB 및 CAM 승인 사본이 필요합니다."]
fn approved_board_preserves_layer_selection_and_finished_drills()
{
    let folder = tempfile::tempdir().unwrap();
    let project = recording(folder.path());
    let state = fs::read(project.root.join("state.json")).unwrap();
    let snapshot = json!({"snapshot_id":"cc37c176-d687-44aa-9491-ad9a332b05ee",
        "content_hash":"64be2a1bc54dfa359a24967a82faf983ce1cc0839aaebf8966c0d85e3c469faf"});
    let options = json!({"layer_ids":[BOTTOM, TOP, MASK]});
    for (format, selected) in [("kicad_pcb", json!({})), ("gerber_job", options.clone())]
    {
        let top = project.preview_output_pcb(&snapshot, format, &selected, None).unwrap();
        let bottom = project.preview_output_pcb(&snapshot, format, &selected, Some(Uuid::parse_str(BOTTOM).unwrap())).unwrap();
        assert_eq!(top["can_build"], true);
        assert_eq!(bottom["can_build"], true);
        assert_eq!(top["pcb_preview"]["view_layer_id"], TOP);
        assert_eq!(bottom["pcb_preview"]["view_layer_id"], BOTTOM);
        assert_eq!(top["review_hash"], bottom["review_hash"]);
        assert_eq!(top["pcb_preview"]["coordinate_policy"], "world_mm_top_view_no_mirror");
        assert_eq!(top["manufacturing_verified"], false);
        assert_eq!(top["physics_verified"], false);
        let omissions = top["omissions"].as_array().unwrap();
        assert!(omissions.iter().any(|row| row["reason"] == "artwork_use_state=unknown"));
        assert!(omissions.iter().any(|row| row["reason"] == "sidecar_only_rf_port"));
    }
    let cam = |options: &Value| project.preview_output_pcb(&snapshot, "gerber_job", options, None).unwrap();
    let original = cam(&options);
    let reordered = cam(&json!({"layer_ids":[TOP, BOTTOM, MASK]}));
    assert_eq!(reordered["can_build"], true);
    assert_ne!(original["review_hash"], reordered["review_hash"]);
    assert_eq!(cam(&json!({"layer_ids":[BOTTOM, TOP]}))["can_build"], false);
    assert_eq!(cam(&json!({"layer_ids":[BOTTOM, TOP, TOP]}))["can_build"], false);
    let job = &original["desktop_cam"]["job"]["FilesAttributes"];
    assert_eq!(job.as_array().unwrap().len(), 6);
    assert_eq!(job[0]["FileFunction"], "Copper,L2,Bot");
    assert_eq!(job[1]["FileFunction"], "Copper,L1,Top");
    assert_eq!(job[2]["FilePolarity"], "Negative");
    let drills = original["desktop_cam"]["drills"].as_array().unwrap();
    assert_eq!(drills.len(), 4);
    let unplated = drills.iter().find(|row| row["plating"] == "unplated").unwrap();
    assert!(unplated["tool_diameter_mm"].is_null());
    assert_eq!(unplated["finished_diameter_mm"].as_f64(), Some(1.));
    assert_eq!(unplated["output"]["file"], "nonplated.xnc");
    let slot = drills.iter().find(|row| row["kind"] == "capsule").unwrap();
    assert_eq!(slot["output"]["file"], "plated.xnc");
    for (key, expected) in [("tool_diameter_mm", 0.46), ("finished_width_mm", 0.4),
        ("finished_length_mm", 1.1), ("plating_thickness_mm", 0.03)]
    {
        assert!((slot[key].as_f64().unwrap() - expected).abs() < 1e-12);
    }
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
}

/// @brief 승인 당시 두 묶음의 검수를 재실행하고 메모리에만 바꾼 파일 역할과 형식을 거절한다.
#[test]
#[ignore = "TRACEWAVE_S50_PCB에 438의 PCB 및 CAM 승인 사본이 필요합니다."]
fn approved_packages_reject_registration_drift_without_editing_history()
{
    let folder = tempfile::tempdir().unwrap();
    let mut project = recording(folder.path());
    let state = fs::read(project.root.join("state.json")).unwrap();
    let board = Uuid::parse_str("e1af5d65-022f-42db-bfdd-60b3b40b7776").unwrap();
    let cam = Uuid::parse_str("64b68ff6-c0df-4ea6-864e-c099fa1d584d").unwrap();
    for (id, digest, count, field) in [
        (board, "a6b0d5f41fa121102f877c7675f619c30053c2aac2bd9f2e01d2e0e41d265ff2", 5, "media_type"),
        (cam, "cb28c006e4d16bdfedcf2d4b29d41682d7a8c19707b44eb40e395ba12bdd3458", 10, "role"),
    ]
    {
        project.output_verification_operation(id, digest, None).unwrap();
        let outcome = if id == board
        {
            project.verify_kicad(Uuid::new_v4(), id, digest).unwrap()
        }
        else
        {
            project.verify_cam(Uuid::new_v4(), id, digest).unwrap()
        };
        assert_eq!(outcome["status"], "passed_profile");
        assert_eq!(outcome["manufacturing_verified"], false);
        assert_eq!(outcome["physics_verified"], false);
        assert_eq!(outcome["verification"]["recipient_application_verified"], false);
        let job = project.state.jobs.values_mut().find(|job| job.id == id).unwrap();
        let entries = &mut job.events.last_mut().unwrap()["operation_result"]["artifacts"];
        assert_eq!(entries.as_array().unwrap().len(), count);
        entries[0][field] = json!("등록 불일치");
        assert!(matches!(project.output_verification_operation(id, digest, None), Err(Error::Integrity(_))));
    }
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
}
