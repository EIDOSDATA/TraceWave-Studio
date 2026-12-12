//! @brief 제조 규칙의 실측량 구분과 원문 조건별 한계의 독립 이력을 대조한다.

use crate::Project;
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 공구 지름의 미정 상태를 0 mm와 구별한다.
fn length(mm: Option<f64>) -> Value
{
    let status = if mm.is_some()
    {
        "user_entered"
    }
    else
    {
        "missing"
    };
    json!({
        "value_si": mm.map(|v| v * 0.001), "dimension": "length", "display_unit": "mm",
        "status": status, "source_refs": [],
    })
}

/// @brief 검사 대상이 하나인 합성 입력에서 해당 규칙의 검사 행을 찾는다.
fn check<'a>(report: &'a Value, key: &str) -> &'a Value
{
    report["checks"].as_array().unwrap().iter().find(|row| row["rule"] == key).unwrap()
}

/// @brief 완성 홀과 도금은 고정하고 실제 설계에 입력한 공구 지름만 바꾼다.
fn drill_case(tool: Option<f64>) -> (Value, Value)
{
    let mut document = super::initial();
    let mut upper = document["stackup"][0].clone();
    upper["id"] = json!(Uuid::from_u128(2501));
    upper["order"] = json!(1);
    upper["z_min"] = length(Some(1.035));
    upper["thickness"] = length(Some(0.035));
    document["stackup"][0]["z_min"] = length(Some(0.0));
    document["stackup"][0]["thickness"] = length(Some(0.035));
    document["stackup"].as_array_mut().unwrap().push(upper);
    document["geometry"] = json!([{
        "id": Uuid::from_u128(2502), "kind": "via", "role": "conductor", "name": "공구 대조 비아",
        "frame_id": document["frames"]["board"]["id"], "layer_id": document["stackup"][0]["id"],
        "end_layer_id": document["stackup"][1]["id"], "net_id": null, "material_ref": null,
        "source_ref": "합성 비아 입력", "include_in_em": false, "include_in_export": true,
        "center": [length(Some(12.0)), length(Some(12.0))],
        "finished_hole_diameter": length(Some(0.6)), "plating_thickness": length(Some(0.05)),
        "tool_hole_diameter": length(tool), "pad_ids": [], "fill": "none",
    }]);
    let folder = tempfile::tempdir().unwrap();
    let mut project = Project::create(&folder.path().join("공구와 완성 홀"), &document).unwrap();
    let values = json!({
        "name": "합성 공구 한계", "version": "시험 1",
        "minimum_tool_hole.mode": "value", "minimum_tool_hole.value": "0.65",
        "minimum_width.mode": "not_applicable", "minimum_clearance.mode": "not_applicable",
        "minimum_edge_clearance.mode": "not_applicable", "minimum_annular_ring.mode": "not_applicable",
        "maximum_via_aspect_ratio.mode": "not_applicable",
    });
    let receipt = project.apply_desktop_manufacturing(project.head(), None, Uuid::new_v4(), &values, "합성 입력").unwrap();
    let profile = receipt.changed_ids[0];
    let revision = receipt.new_revision;
    project.save(revision).unwrap();
    let scope = json!({"inclusion": "all", "target_ids": [], "manufacturing_profile_id": profile});
    let public = project.public_rule_check(revision, &scope).unwrap();
    let desktop = project.desktop_check_saved_manufacturing(revision, profile, "all").unwrap();
    let excluded = project.desktop_check_saved_manufacturing(revision, profile, "em").unwrap();
    assert_eq!(check(&excluded, "minimum_tool_hole")["status"], "not_applicable");
    assert!(excluded["checks"].as_array().unwrap().iter().all(|row| row["rule"] != "via_tool_relation"));
    assert_eq!(project.read_revision(revision).unwrap()["geometry"], document["geometry"]);
    assert_eq!(desktop["manufacturing_verified"], false);
    (desktop, public)
}

/// @brief 공구 하한을 만족하더라도 완성 홀과 도금에 맞지 않는 공구면 제조 전용 검사에서 위반을 유지한다.
#[test]
fn tool_limit_does_not_hide_finished_hole_mismatch()
{
    let (valid, _) = drill_case(Some(0.7));
    let limit = check(&valid, "minimum_tool_hole");
    assert_eq!(limit["status"], "passed");
    assert!((limit["measured"].as_f64().unwrap() - 0.7).abs() < 1e-12);
    assert_eq!(valid["counts"]["failed"], 0);
    assert_eq!(check(&valid, "via_tool_relation")["status"], "passed");
    let (invalid, public) = drill_case(Some(0.9));
    assert_eq!(check(&invalid, "minimum_tool_hole")["status"], "passed");
    assert_eq!(invalid["status"], "failed");
    let relation = check(&invalid, "via_tool_relation");
    assert_eq!(relation, check(&public, "via_tool_relation"));
    assert_eq!(relation["status"], "failed");
    assert!((relation["measured"].as_f64().unwrap() - 0.9).abs() < 1e-12);
    assert!((relation["limit"].as_f64().unwrap() - 0.7).abs() < 1e-12);
    assert_eq!(relation["unit"], "mm");
    assert_eq!(relation["location_mm"], json!([12.0, 12.0]));
    assert_eq!(relation["object_ids"], json!([Uuid::from_u128(2502)]));
    assert_eq!(invalid["rule_counts"]["via_tool_relation"]["failed"], 1);
}

/// @brief 공구 입력이 없으면 완성 홀과 도금으로 공구 치수를 대신 채우지 않는다.
#[test]
fn absent_tool_is_not_a_derived_drill_size()
{
    let (desktop, public) = drill_case(None);
    for key in ["minimum_tool_hole", "via_tool_relation"]
    {
        let row = check(&desktop, key);
        assert_eq!(row, check(&public, key));
        assert_eq!(row["status"], "not_evaluated");
        assert_eq!(row.get("measured"), Some(&Value::Null));
    }
    assert_eq!(desktop["status"], "not_evaluated");
}
