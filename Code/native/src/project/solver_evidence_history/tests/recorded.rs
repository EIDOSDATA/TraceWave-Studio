//! @brief 시안 80의 문헌 도체와 원호를 독립 사본에서 조회하고 실제 부모 개정으로 검증한다.

use super::*;
use crate::project::recorded_fixture::open_copy;

const ENVIRONMENT: &str = "TRACEWAVE_UI24_HISTORY";

/// @brief 문헌 도체의 생성·이름 변경·취소·다시 실행과 현재 적용한 두 편집을 구분한다.
#[test]
#[ignore = "TRACEWAVE_UI24_HISTORY 아래에 시안80 도체 이력 검수본이 필요합니다."]
fn approved_conductor_preserves_parent_names_and_original_command()
{
    let base = tempfile::tempdir().unwrap();
    fs::create_dir(base.path().join("시안80 도체 이력")).unwrap();
    let name = "시안80 도체 이력/Rust 프로젝트";
    let project = open_copy(ENVIRONMENT, base.path(), name,
        "f7a26f343a3f007bd8f6090edeae80bf0d7182294a1a398a08511aa8b81f8272");
    let file = project.root.join("state.json");
    let state = fs::read(&file).unwrap();
    let revision = project.saved_revision();
    let geometry = Uuid::parse_str("48fcbc62-a5c0-54b1-a24e-eec2d46b795e").unwrap();
    let revisions = [
        "68726bab-7d8b-48d7-badd-a6fb8dfe5c59",
        "4dbd63e2-1aee-4cc1-9e7a-4786d90ba66a",
        "44ace4f4-9c21-492f-91ed-04a51ee6f0b0",
        "d6966408-f677-4e71-bad2-4a6f1eddbb9d",
        "faee384b-04da-4cfe-a768-45c10be5b533",
    ];
    assert_eq!(revision.to_string(), revisions[0]);
    let applied = project.project_evidence(revision, None).unwrap();
    assert_eq!(applied["history_total"], 2);
    assert_eq!(applied["history"][0][1], revisions[2]);
    assert_eq!(applied["history_context"][0]["target_id"], json!(geometry));
    assert_eq!(applied["history_context"][0]["name"], "모노폴 이력 검수");
    let page = project.desktop_geometry_history(revision, geometry, 0).unwrap();
    assert_eq!(page["status"], "complete");
    let rows = page["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    let renamed = "8fea23c2-66ad-4d22-8b11-0c9b23312047";
    assert_eq!(rows[2]["command_id"], renamed);
    assert_eq!(rows[3]["command_type"], "template_instance.apply");
    assert_eq!(rows[3]["action"], "added");
    for (index, row) in rows.iter().enumerate()
    {
        assert_eq!(row["revision_id"], revisions[index]);
        assert_eq!(row["parent_revision_id"], revisions[index + 1]);
        let document = project.read_revision(Uuid::parse_str(revisions[index]).unwrap()).unwrap();
        let origin = &document["extensions"]["rfad.template-origin"]["instances"][0];
        assert_eq!(origin["record_hash"], "679bfa183a253758d0f6a21aeaa8fe89dc45a05bcfe6cebb97c536e3d038817f");
        assert_eq!(origin["inputs"]["length"]["value_si"].as_f64(), Some(0.029826290464285716));
        if index < 3
        {
            assert_eq!(row["fields"], json!(["name"]));
            assert_eq!(row["before"]["name"], rows[index + 1]["after"]["name"]);
            assert_eq!(row["command_type"], "geometry.set");
        }
        if index < 2
        {
            assert_eq!(row["history_action"]["direction"], ["redo", "undo"][index]);
            assert_eq!(row["history_action"]["target_command_id"], renamed);
        }
    }
    assert_eq!(rows[0]["after"]["name"], "모노폴 이력 검수");
    assert_eq!(rows[1]["after"]["name"], "면 01");
    assert_eq!(rows[2]["after"]["name"], "모노폴 이력 검수");
    assert_eq!(rows[3]["after"]["name"], "면 01");
    assert!(matches!(project.desktop_geometry_history(Uuid::parse_str(revisions[1]).unwrap(), geometry, 0),
        Err(Error::Conflict(_))));
    drop(project);
    let project = Project::open(&base.path().join(name)).unwrap();
    assert_eq!(project.desktop_geometry_history(revision, geometry, 0).unwrap(), page);
    assert_eq!(project.project_evidence(revision, None).unwrap(), applied);
    assert_eq!(fs::read(file).unwrap(), state);
}

/// @brief 원호가 그대로인 부모 구간도 빠짐없이 따라가며 변경 필드와 페이지 경계를 구분한다.
#[test]
#[ignore = "TRACEWAVE_UI24_HISTORY 아래에 시안80 이전 이력 검수본이 필요합니다."]
fn approved_arc_keeps_the_empty_middle_page_and_parameter_binding()
{
    let base = tempfile::tempdir().unwrap();
    fs::create_dir(base.path().join("시안80 이전 이력")).unwrap();
    let project = open_copy(ENVIRONMENT, base.path(), "시안80 이전 이력/Rust",
        "a39c19d00044d15aef06df180f9211223eed41f82e50916c30e7007b57b35601");
    let revision = project.saved_revision();
    let geometry = Uuid::parse_str("1e77bf97-8129-4029-b20f-7519810a7e2c").unwrap();
    let state = fs::read(project.root.join("state.json")).unwrap();
    assert!(project.desktop_geometry_source(revision, geometry).unwrap()["adoption"].is_null());
    let first = project.desktop_geometry_history(revision, geometry, 0).unwrap();
    assert_eq!(first["status"], "continued");
    assert_eq!(first["next_offset"], 12);
    let rows = first["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["revision_id"], "2bcbb4e7-c274-43c8-8dac-5af15afa2140");
    assert_eq!(rows[0]["fields"], json!(["include_in_export"]));
    assert_eq!(rows[0]["before"]["include_in_export"], true);
    assert_eq!(rows[0]["after"]["include_in_export"], false);
    assert_eq!(rows[1]["revision_id"], "c36a9805-42e7-4f32-9b91-b2efa03ef8cd");
    assert_eq!(rows[1]["fields"], json!(["center", "name"]));
    assert_eq!(rows[1]["before"]["center"][0]["value_si"].as_f64(), Some(0.011));
    assert_eq!(rows[1]["after"]["center"][0]["parameter_id"], "f522f336-cdcd-4953-ada3-cd72bdb89a32");
    assert_eq!(rows[1]["after"]["name"], "파생 수식을 참조한 원호");
    let middle = project.desktop_geometry_history(revision, geometry, 12).unwrap();
    assert_eq!(middle["status"], "continued");
    assert_eq!(middle["rows"], json!([]));
    assert_eq!(middle["next_offset"], 24);
    let last = project.desktop_geometry_history(revision, geometry, 24).unwrap();
    assert_eq!(last["status"], "complete");
    assert_eq!(last["rows"], json!([]));
    assert!(last["next_offset"].is_null());
    assert!(matches!(project.desktop_geometry_history(revision, geometry, 32), Err(Error::Schema(_))));
    assert!(matches!(project.desktop_geometry_history(revision, Uuid::nil(), 0), Err(Error::NotFound(_))));
    assert_eq!(project.desktop_geometry_history(revision, geometry, 0).unwrap(), first);
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
}
