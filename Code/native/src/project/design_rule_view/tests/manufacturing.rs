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

/// @brief 규칙 목록의 순서와 무관하게 검사에 지정한 규칙을 고른다.
fn saved_profile(project: &Project, id: Uuid) -> Value
{
    let saved = project.desktop_saved_manufacturing(project.saved_revision()).unwrap();
    saved["records"].as_array().unwrap().iter().find(|row| row["id"] == json!(id)).unwrap().clone()
}

/// @brief 표시 단위와 목표 연결을 바꿔도 각 검사에서 지정한 규칙과 당시 출처를 복원한다.
#[test]
fn saved_manufacturing_result_restores_profile_at_check_time()
{
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("제조 검사별 표시 단위");
    let (mut project, target) = super::with_target(&path, &super::initial());
    let mut profiles = Vec::new();
    for name in ["예비 공정", "선택 공정"]
    {
        let values = json!({
            "name": name, "version": "1", "minimum_width.mode": "value",
            "minimum_width.value": "180", "minimum_width.unit": "um"
        });
        let receipt = project.apply_desktop_manufacturing(project.head(), None, Uuid::new_v4(), &values, name).unwrap();
        project.save(receipt.new_revision).unwrap();
        profiles.push(receipt.changed_ids[0]);
    }
    let profile = profiles[1];
    let first = super::set_limits(&mut project, target, json!({"manufacturing_profile_id":profile}));
    let before = saved_profile(&project, profile);
    assert_eq!(before["targets"][0]["id"], json!(target));
    let first_report = project.desktop_check_saved_manufacturing(first, profile, "export").unwrap();
    let changes = json!({"version":"2", "minimum_width.unit":"mm"});
    let edit = project.apply_desktop_manufacturing(first, Some(profile), Uuid::new_v4(), &changes, "단위 변경").unwrap();
    project.save(edit.new_revision).unwrap();
    let last = super::set_limits(&mut project, target, json!({"manufacturing_profile_id":profiles[0]}));
    let after = saved_profile(&project, profile);
    assert_eq!(after["targets"], json!([]));
    let last_report = project.desktop_check_saved_manufacturing(last, profile, "export").unwrap();
    project.desktop_check_saved_target_constraints(last, target).unwrap();
    drop(project);

    let project = Project::open(&path).unwrap();
    let history = project.desktop_rule_history().unwrap();
    assert_eq!(history.len(), 3);
    for (index, (report, expected, unit)) in [(first_report, before, "um"), (last_report, after, "mm")].into_iter().enumerate()
    {
        let id = history[index]["report_id"].as_str().unwrap();
        let (original, record) = project.desktop_saved_manufacturing_result(id).unwrap();
        assert_eq!(original, report);
        assert_eq!(record, expected);
        let fields = record["fields"].as_array().unwrap();
        assert_eq!(fields.iter().find(|field| field["key"] == "minimum_width.unit").unwrap()["value"], unit);
    }
    let other = history[2]["report_id"].as_str().unwrap();
    assert!(project.desktop_saved_manufacturing_result(other).is_err());
    assert_eq!(project.desktop_rule_history().unwrap(), history);
}

/// @brief 영을 허용하는 세 항목과 양수만 허용하는 세 항목의 입력 경계를 대조한다.
#[test]
fn manufacturing_limits_accept_zero_only_where_the_saved_rule_does()
{
    for (key, unit, accepts_zero) in [
        ("minimum_width", "mm", false),
        ("minimum_clearance", "um", true),
        ("minimum_edge_clearance", "m", true),
        ("minimum_tool_hole", "mm", false),
        ("minimum_annular_ring", "mm", true),
        ("maximum_via_aspect_ratio", "1", false),
    ]
    {
        for value in ["0", "-0.00"]
        {
            assert_eq!(Project::check_desktop_manufacturing_limit(key, value, unit).is_ok(), accepts_zero);
        }
        for value in ["-1", "", "잘못된 입력", "1e999"]
        {
            assert!(Project::check_desktop_manufacturing_limit(key, value, unit).is_err());
        }
        Project::check_desktop_manufacturing_limit(key, "1_0", unit).unwrap();
    }
}

/// @brief 거리 상한은 미터로 비교하며 무차원 비율에는 적용하지 않는다.
#[test]
fn manufacturing_length_checks_units_and_si_ceiling()
{
    let key = "minimum_width";
    Project::check_desktop_manufacturing_limit(key, "2000000", "mm").unwrap();
    let error = Project::check_desktop_manufacturing_limit(key, "2000001", "mm").unwrap_err();
    assert!(matches!(error, crate::Error::Diagnostic { code: "E_RESOURCE", .. }));
    assert!(Project::check_desktop_manufacturing_limit(key, "1", "1").is_err());
    assert!(Project::check_desktop_manufacturing_limit(key, "1e-322", "um").is_err());
    assert!(Project::check_desktop_manufacturing_limit("unknown", "1", "mm").is_err());
    Project::check_desktop_manufacturing_limit("maximum_via_aspect_ratio", "2001", "1").unwrap();
}

/// @brief 중복 적용 없이 폭 오류를 고쳐도 간격 영과 미정, 이전 개정은 각각 보존된다.
#[test]
fn corrected_manufacturing_width_keeps_zero_clearance_and_replays_once()
{
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("폭과 간격 교정");
    let mut project = Project::create(&folder, &super::initial()).unwrap();
    let initial = project.saved_revision();
    let command = Uuid::new_v4();
    let reason = "폭 경계 교정";
    let mut values = json!({
        "name":"시제품", "version":"초안 1",
        "minimum_width.mode":"value", "minimum_width.value":"0",
        "minimum_clearance.mode":"value", "minimum_clearance.value":"0",
    });
    let error = project.apply_desktop_manufacturing(initial, None, command, &values, reason).unwrap_err();
    assert!(error.to_string().contains("제조 규칙의 수치 범위"));
    assert_eq!(project.head(), initial);
    assert_eq!(project.history_status().undo_count, 0);
    values["minimum_width.value"] = json!("0.125");
    let receipt = project.apply_desktop_manufacturing(initial, None, command, &values, reason).unwrap();
    project.save(receipt.new_revision).unwrap();
    drop(project);
    let mut reopened = Project::open(&folder).unwrap();
    assert_eq!(reopened.apply_desktop_manufacturing(initial, None, command, &values, reason).unwrap(), receipt);
    assert_eq!(reopened.history_status().undo_count, 1);
    let document = reopened.read_revision(receipt.new_revision).unwrap();
    let rules = &document["manufacturing_profiles"][0]["rules"];
    assert_eq!(rules["minimum_width"]["value_si"], 0.000125);
    assert_eq!(rules["minimum_clearance"]["value_si"], 0.0);
    assert_eq!(rules["minimum_tool_hole"]["status"], "missing");
}
