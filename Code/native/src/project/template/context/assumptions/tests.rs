//! @brief 문헌 형상별 출처와 생성 당시 기록을 별도 프로젝트 및 복원 ZIP에서 대조한다.

use super::*;
use crate::Project;
use crate::project::template::{ORIGIN_KEY, cards};
use std::path::Path;
use uuid::Uuid;

mod recorded;

/// @brief 실제 내장 문헌의 형상만 채택하고 초기식이나 급전을 사용하지 않는다.
fn adopt(base: &Path, geometry_id: &str) -> Project
{
    let input: Value = serde_json::from_slice(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/initial.json"))).unwrap();
    let card = cards().iter().find(|card| card["evidence"]["geometry_id"] == geometry_id).unwrap();
    let mut fields = json!({});
    for field in rows(&card["input_fields"])
    {
        let key = field["key"].as_str().unwrap();
        fields[key] = match key
        {
            "offset_x" => json!({"value":"30", "unit":"mm"}),
            "offset_y" => json!({"value":"20", "unit":"mm"}),
            _ => json!({"source":"card"}),
        };
    }
    let mut request = json!({
        "expected_revision":input["revision_id"], "instance_id":Uuid::new_v4(), "mode":"explicit_geometry",
        "template":{"template_id":card["template_id"], "version":card["version"], "content_hash":card["content_hash"]},
        "binding":{"board_id":input["board"]["id"], "frame_id":input["board"]["frame_id"],
            "layer_id":input["stackup"][0]["id"], "material_id":null},
        "explicit_inputs":fields, "port":null, "seed":null, "target_refs":[]
    });
    let mut project = Project::create(&base.join(geometry_id), &input).unwrap();
    let preview = project.preview_desktop_template(&request).unwrap();
    assert_eq!(preview["can_apply"], true, "{preview}");
    request["preview_hash"] = preview["preview_hash"].clone();
    let receipt = project.apply_desktop_template(Uuid::new_v4(), &request).unwrap();
    project.save(receipt.new_revision).unwrap();
    project
}

/// @brief 외부 원문을 포함하지 않는 ZIP을 새 경로에 복원하고 봉인 카드와 출처 표를 대조한다.
fn restore(base: &Path, project: &Project) -> Project
{
    let zip = base.join("문헌 채택.zip");
    let preview = crate::preview_project_archive(project, false).unwrap();
    crate::build_project_archive(project, false, preview["review_hash"].as_str().unwrap(), &zip).unwrap();
    let path = base.join("문헌 복원");
    let review = crate::review_archive_for_restore(&zip, &path).unwrap();
    crate::restore_project_archive(&zip, &path, review["review_hash"].as_str().unwrap()).unwrap();
    let restored = Project::open(&path).unwrap();
    let revision = project.saved_revision();
    assert_eq!(restored.saved_revision(), revision);
    assert_eq!(restored.read_revision(revision).unwrap(), project.read_revision(revision).unwrap());
    assert_eq!(restored.project_evidence(revision, None).unwrap()["records"],
        project.project_evidence(revision, None).unwrap()["records"]);
    restored
}

/// @brief 동일 PDF를 사용한 두 카드 중 G009만 두께 불일치를 기록하고 G031은 ZIP의 원문 해시를 유지한다.
#[test]
fn restored_literature_keeps_card_specific_conflicts_and_omissions()
{
    for id in ["G008", "G009", "G031"]
    {
        let root = tempfile::tempdir().unwrap();
        let project = adopt(root.path(), id);
        let restored = restore(root.path(), &project);
        let revision = restored.saved_revision();
        let document = restored.read_revision(revision).unwrap();
        let record = &document["extensions"][ORIGIN_KEY]["instances"][0];
        let card = &record["card"];
        let evidence = &card["evidence"];
        let report = restored.project_evidence(revision, None).unwrap();
        let row = &report["records"][0];
        let source = row["source"].as_str().unwrap();
        let assumptions = row["assumptions"].as_str().unwrap();
        assert_eq!(evidence["geometry_id"], id);
        assert!(source.contains(record["record_hash"].as_str().unwrap()));
        assert_eq!(assumptions.contains("0.034 inch"), id == "G009");
        assert!(!assumptions.contains("사용자 가정"));
        for values in [&card["assumptions"], &card["limitations"], &evidence["omitted"], &evidence["unknown"]]
        {
            for item in rows(values)
            {
                assert!(assumptions.contains(item.as_str().unwrap()), "{id} {item}");
            }
        }
        let keys = if id == "G031"
        {
            ["archive_path", "archive_sha256", "inner_sha256"]
        }
        else
        {
            ["path", "sha256", "locator"]
        };
        for key in keys
        {
            assert!(source.contains(evidence[key].as_str().unwrap()), "{id} {key}");
        }
        for shape in rows(&record["objects"]["geometry"])
        {
            let geometry = serde_json::from_value(shape["id"].clone()).unwrap();
            let detail = restored.desktop_geometry_source(revision, geometry).unwrap();
            assert_eq!(detail["adoption"]["evidence"], *evidence);
            assert_eq!(detail["adoption"]["record_hash"], record["record_hash"]);
            assert!(detail["adoption"]["estimate"].is_null());
        }
    }
}
