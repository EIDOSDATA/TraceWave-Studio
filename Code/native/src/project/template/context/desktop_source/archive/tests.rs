//! @brief 문헌 ZIP의 실제 두 단계와 카드가 지정한 세 원문을 읽기 전용으로 대조한다.

use super::*;
use crate::project::template::cards;
use serde_json::json;
use std::fs;
use std::path::PathBuf;

const G031: &str = "literature.g031_pca20006_arc";

/// @brief 채택 전의 잘못된 개정·역할과 직접 PDF에만 연결된 카드는 ZIP을 읽기 전에 거부한다.
#[test]
fn archive_source_requires_current_revision_and_supported_role()
{
    let folder = tempfile::tempdir().unwrap();
    let revision = Uuid::new_v4();
    let document = json!({"schema_version":"rfad.project/0.6","project_id":Uuid::new_v4(),"revision_id":revision});
    let project = Project::create(&folder.path().join("카드 조회"), &document).unwrap();
    let path = folder.path().join("다른 출처.zip");
    let read = |id, card: &str, role: &str| project.desktop_template_archive_member(id, card, &path, role);
    assert!(matches!(read(Uuid::nil(), G031, "top_copper"), Err(Error::Conflict(_))));
    assert!(matches!(read(revision, G031, "../400059.GTL"), Err(Error::Unsupported(_))));
    assert!(matches!(read(revision, "literature.g001_nwp008_monopole", "schematic_layout"), Err(Error::Unsupported(_))));
    fs::write(&path, b"PK").unwrap();
    assert!(matches!(read(revision, G031, "top_copper"), Err(Error::Integrity(_))));
    assert_eq!(project.head(), revision);
}

/// @brief 실제 G031의 Gerber 두 항목과 PDF를 읽고 내부 단계별 해시 오류도 차단한다.
#[test]
#[ignore = "TRACEWAVE_G031_ARCHIVE에 봉인한 Nordic PCA20006 하드웨어 ZIP 경로가 필요합니다."]
fn actual_g031_members_match_all_three_digests()
{
    let path = PathBuf::from(std::env::var_os("TRACEWAVE_G031_ARCHIVE").unwrap());
    let folder = tempfile::tempdir().unwrap();
    let revision = Uuid::new_v4();
    let document = json!({"schema_version":"rfad.project/0.6","project_id":Uuid::new_v4(),"revision_id":revision});
    let project = Project::create(&folder.path().join("문헌 대조"), &document).unwrap();
    let state = fs::read(project.root.join("state.json")).unwrap();
    let card = cards().iter().find(|card| card["template_id"] == G031).unwrap();
    let evidence = &card["evidence"];
    for (role, bytes) in [("top_copper", 24_281), ("outline_reference", 5_592), ("schematic_layout", 1_369_035)]
    {
        let raw = project.desktop_template_archive_member(revision, G031, &path, role).unwrap();
        let expected = rows(&evidence["members"]).iter().find(|member| member["role"] == role).unwrap();
        assert_eq!(raw.len(), bytes);
        assert_eq!(expected["sha256"], sha256(&raw));
    }
    let mut wrong = evidence.clone();
    wrong["inner_sha256"] = json!("0".repeat(64));
    assert!(matches!(from_archive(&wrong, &path, "top_copper"), Err(Error::Integrity(_))));
    let mut wrong = evidence.clone();
    wrong["members"][0]["sha256"] = json!("0".repeat(64));
    assert!(matches!(from_archive(&wrong, &path, "top_copper"), Err(Error::Integrity(_))));
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
}

/// @brief 실제 G031 카드로 생성한 도체를 저장하고 다시 열어 채택한 카드의 내부 문헌을 검증한다.
#[test]
#[ignore = "TRACEWAVE_G031_ARCHIVE에 봉인한 Nordic PCA20006 하드웨어 ZIP 경로가 필요합니다."]
fn reopened_adopted_conductor_reads_its_own_archive()
{
    let path = PathBuf::from(std::env::var_os("TRACEWAVE_G031_ARCHIVE").unwrap());
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("채택한 문헌");
    let document: Value = serde_json::from_slice(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/initial.json"))).unwrap();
    let card = cards().iter().find(|card| card["template_id"] == G031).unwrap();
    let mut inputs = json!({});
    for row in rows(&card["input_fields"])
    {
        let key = row["key"].as_str().unwrap();
        inputs[key] = match key
        {
            "offset_x" => json!({"value":"30", "unit":"mm"}),
            "offset_y" => json!({"value":"20", "unit":"mm"}),
            _ => json!({"source":"card"}),
        };
    }
    let instance = Uuid::new_v4();
    let request = json!({
        "expected_revision":document["revision_id"],"instance_id":instance, "mode":"explicit_geometry",
        "template":{"template_id":G031, "version":card["version"],"content_hash":card["content_hash"]},
        "binding":{"board_id":document["board"]["id"],"frame_id":document["board"]["frame_id"],
            "layer_id":document["stackup"][0]["id"],"material_id":null},
        "explicit_inputs":inputs,"port":null,"seed":null,"target_refs":[]
    });
    let review = crate::project::template::review(&document, instance, &request).unwrap();
    let candidate = review.document.unwrap_or_else(|| panic!("{}", review.response));
    let origin = &crate::project::template::preserved_origins(&candidate).ok().unwrap()[0];
    let id = serde_json::from_value(origin["objects"]["geometry"][0]["id"].clone()).unwrap();
    let project = Project::create(&root, &candidate).unwrap();
    let revision = project.head();
    drop(project);
    let project = Project::open(&root).unwrap();
    let source = project.desktop_geometry_source(revision, id).unwrap();
    assert_eq!(source["adoption"]["evidence"], card["evidence"]);
    let raw = project.desktop_geometry_archive_member(revision, id, &path, "schematic_layout").unwrap();
    assert_eq!(sha256(&raw), "e328c2c6d9192b326db2289ae6d473780f08fd696e7eb268521bcfa1ab2fb8c9");
    assert_eq!(project.desktop_geometry_source(revision, id).unwrap(), source);
    assert_eq!(project.saved_revision(), revision);
}
