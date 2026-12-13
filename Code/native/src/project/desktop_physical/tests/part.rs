//! @brief 외부 물체의 이동·회전 및 봉인한 STEP 원본의 보존을 검증한다.

use super::*;

mod import;

/// @brief 좌표점 하나를 넣은 합성 Part 21 바이트다. OCCT 형상이나 고체의 유효성을 판정하지 않는다.
const PART_STEP_BYTES: &[u8] = concat!(
    "ISO-10303-21;\n",
    "HEADER;\n",
    "FILE_DESCRIPTION(('Placement metadata'),'2;1');\n",
    "FILE_NAME('sample.stp','2026-01-01T00:00:00',('TraceWave'),('TraceWave'),'fixture','fixture','');\n",
    "FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\n",
    "ENDSEC;\n",
    "DATA;\n",
    "#1=CARTESIAN_POINT('',(0.,0.,0.));\n",
    "ENDSEC;\n",
    "END-ISO-10303-21;\n",
).as_bytes();

/// @brief 위 고정 바이트를 SHA-256으로 별도 계산한 대조값이다.
const PART_STEP_DIGEST: &str = "870d7324fc84e8978fd87f563b8fe57f242ecc52ff67388885c61f9bd6977ed2";

/// @brief 외부 파일 경로 없이 두 개의 봉인 청크만 가진 저장 개정을 만든다.
fn part_step_source(id: Uuid) -> Value
{
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    let mut source = initial();
    let scenario = Uuid::from_u128(2100);
    let missing = source["stackup"][0]["z_min"].clone();
    let encoded = STANDARD.encode(PART_STEP_BYTES);
    let chunks = json!([&encoded[..64], &encoded[64..]]);
    let (sealed, bytes) = crate::cadrun::prepare_step(&json!("외부 물체.stp"), &chunks).unwrap();
    assert_eq!(bytes.as_slice(), PART_STEP_BYTES);
    assert_eq!(sealed["sha256"], PART_STEP_DIGEST);
    source["extensions"][physical_setup::KEY] = json!({
        "schema": physical_setup::PROFILE,
        "active_scenario_id": scenario,
        "stack": null,
        "surfaces": [],
        "scenarios": [{"id":scenario, "name":"설치 환경", "source_refs":["설치 원문"]}],
        "parts": [{
            "id": id, "scenario_id": scenario, "name":"봉인 부품", "kind":"step",
            "x":fixture_length(12.0), "y":fixture_length(4.0), "z":fixture_length(0.0),
            "yaw":{"value_si":0.0, "dimension":"angle", "display_unit":"deg",
                "status":"user_entered", "source_refs":["조립 도면"]},
            "width": missing, "height": missing, "depth": missing, "material_id": null,
            "visible": true, "include_in_export": false, "include_in_em": false,
            "source_refs":["부품 원문"], "step": sealed
        }]
    });
    source
}

/// @brief STEP 청크를 다시 보내지 않고 기존 물체 ID와 편집 필드만 지정한다.
fn part_step_edit(id: Uuid, changes: Value) -> Value
{
    json!({
        "section": "part",
        "record_id": id,
        "operation": "set",
        "changes": changes,
        "reason": "설치 위치 검토",
    })
}

/// @brief 원본의 이름, 청크 경계, SHA-256과 복원한 실제 바이트를 각각 대조한다.
fn assert_step_preserved(document: &Value, original: &Value)
{
    let key = physical_setup::KEY;
    let setup = &document["extensions"][key];
    let before = &original["extensions"][key];
    assert_eq!(setup["scenarios"], before["scenarios"]);
    assert_eq!(setup["active_scenario_id"], before["active_scenario_id"]);
    assert_eq!(setup["parts"].as_array().unwrap().len(), 1);
    let part = &setup["parts"][0];
    assert_eq!(part["id"], before["parts"][0]["id"]);
    assert_eq!(part["scenario_id"], before["parts"][0]["scenario_id"]);
    assert_eq!(part["step"], before["parts"][0]["step"]);
    assert_eq!(part["step"]["sha256"], PART_STEP_DIGEST);
    assert_eq!(crate::cadrun::saved_step_bytes(&part["step"]).unwrap().as_slice(), PART_STEP_BYTES);
    assert_eq!(document["extensions"]["rfad.network-library"], original["extensions"]["rfad.network-library"]);
}

/// @brief 저장 STEP 물체의 이동과 평면 회전은 사본 검토 후 한 번만 반영하고 이력에는 원본을 중복하지 않는다.
#[test]
fn part_step_transform_replay_and_history_preserve_sealed_bytes()
{
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("외부 물체 원본");
    let id = Uuid::from_u128(2101);
    let source = part_step_source(id);
    let mut project = Project::create(&path, &source).unwrap();
    let revision = project.head();
    let original = project.desktop_physical_setup(revision, "part", Some(id), false).unwrap();
    assert_eq!(original["step"], json!({"name":"외부 물체.stp", "sha256":PART_STEP_DIGEST}));
    assert_eq!(original["cad_configured"], false);
    let edit = part_step_edit(id, json!({"x":"13", "y":"-3", "z":"2.5", "yaw":"-90"}));
    let preview = project.preview_desktop_physical_setup(revision, &edit).unwrap();
    assert_eq!(preview["record_id"], json!(id));
    assert_eq!(preview["step"], original["step"]);
    for (key, value) in [("x", "13"), ("y", "-3"), ("z", "2.5"), ("yaw", "-90")]
    {
        let field = preview["fields"].as_array().unwrap().iter().find(|row| row["key"] == key).unwrap();
        assert_eq!(field["value"], value);
    }
    assert_eq!(project.desktop_physical_setup(revision, "part", Some(id), false).unwrap(), original);
    assert_eq!(project.head(), revision);
    assert_eq!(project.saved_revision(), revision);
    assert_eq!(project.history_status().undo_count, 0);
    assert!(project.state.receipts.is_empty());
    assert!(project.state.epoch.is_none());

    let command = Uuid::new_v4();
    let receipt = project.apply_desktop_physical_setup(revision, command, &edit).unwrap();
    let applied = receipt.new_revision;
    assert_eq!(receipt.changed_ids, vec![id]);
    assert_eq!(project.saved_revision(), revision);
    assert_eq!(project.head(), applied);
    let current = project.desktop_physical_setup(applied, "part", Some(id), false).unwrap();
    assert_eq!(current["fields"], preview["fields"]);
    assert_eq!(current["source_refs"], json!(["부품 원문", "사용자 변경 사유: 설치 위치 검토"]));
    let edited = project.read_revision(applied).unwrap();
    assert_step_preserved(&edited, &source);
    let part = &edited["extensions"][physical_setup::KEY]["parts"][0];
    for (key, target) in [("x", 0.013), ("y", -0.003), ("z", 0.0025), ("yaw", -std::f64::consts::FRAC_PI_2)]
    {
        assert!((part[key]["value_si"].as_f64().unwrap() - target).abs() < 1e-14);
    }
    assert_eq!(part["yaw"]["source_refs"], json!(["조립 도면", "사용자 변경 사유: 설치 위치 검토"]));
    let (apply, inverse) = physical_setup::archive_commands(&source, &edited, &receipt.changed_ids, false).unwrap();
    for record in [&apply["payload"], &inverse["payload"]]
    {
        assert_eq!(record["record_id"], json!(id));
        assert_eq!(record["record"]["kind"], "step");
        assert!(record["record"].get("step").is_none());
    }
    project.save(applied).unwrap();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.saved_revision(), applied);
    assert_eq!(project.apply_desktop_physical_setup(revision, command, &edit).unwrap(), receipt);
    assert!(project.apply_desktop_physical_setup(revision, command, &part_step_edit(id, json!({"x":"14"}))).is_err());
    assert!(project.apply_desktop_physical_setup(revision, Uuid::new_v4(), &edit).is_err());
    assert!(project.preview_desktop_physical_setup(revision, &edit).is_err());
    assert_eq!(project.history_status().undo_count, 1);
    assert_eq!(project.head(), applied);
    assert_eq!(project.read_revision(applied).unwrap(), edited);
    let undo = project.undo(&history_request(applied)).unwrap();
    let restored = project.read_revision(undo.new_revision).unwrap();
    assert_eq!(restored["extensions"], source["extensions"]);
    assert_step_preserved(&restored, &source);
    let redo = project.redo(&history_request(undo.new_revision)).unwrap();
    let replayed = project.read_revision(redo.new_revision).unwrap();
    assert_eq!(replayed["extensions"], edited["extensions"]);
    assert_step_preserved(&replayed, &source);
    assert_eq!(project.saved_revision(), applied);
    assert_eq!(project.read_revision(revision).unwrap(), source);
    assert_eq!(project.read_revision(applied).unwrap(), edited);
}

/// @brief 표시·STEP 출력·해석 포함을 개별 전환하고 미지원 해석 진단이 원본 저장과 구분되는지 확인한다.
#[test]
fn part_step_flags_preserve_placement_and_distinguish_unsupported_em()
{
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("부품 포함 범위");
    let id = Uuid::from_u128(2102);
    let source = part_step_source(id);
    let key = physical_setup::KEY;
    let scenario = serde_json::from_value::<Uuid>(source["extensions"][key]["active_scenario_id"].clone()).unwrap();
    let mut project = Project::create(&path, &source).unwrap();
    let revision = project.head();
    let name = format!("part.{id}.include_in_em");
    for (field, expected) in [
        ("visible", [false, false, false]),
        ("include_in_export", [false, true, false]),
        ("include_in_em", [false, true, true]),
    ]
    {
        let base = project.head();
        let edit = part_step_edit(id, json!({(field):field != "visible"}));
        let preview = project.preview_desktop_physical_setup(base, &edit).unwrap();
        assert_eq!(project.head(), base);
        let update = project.apply_desktop_physical_setup(base, Uuid::new_v4(), &edit).unwrap();
        if field == "visible"
        {
            assert_eq!(json!(update.invalidation_set), json!(["revision", "geometry"]));
        }
        let view = project.desktop_scenario_selection(update.new_revision, Some(scenario)).unwrap();
        let part = &view["parts"][0];
        assert_eq!(part["id"], json!(id));
        assert_eq!(part["visible"], expected[0]);
        assert_eq!(part["include_in_export"], expected[1]);
        assert_eq!(part["include_in_em"], expected[2]);
        let reason = if expected[2]
        {
            "unsupported_in_profile"
        }
        else
        {
            "excluded_by_user"
        };
        assert_eq!(view["em_status"], json!([{"section":"part", "id":id, "reason":reason}]));
        assert_eq!(view["em_status"], preview["em_status"]);
        let problems = project.desktop_design_problems("em").unwrap();
        let blocked = problems["diagnostics"].as_array().unwrap().iter().any(|row|
        {
            row["code"] == "E_UNSUPPORTED" && row["details"]["field_path"] == name
        });
        assert_eq!(blocked, expected[2]);
        let document = project.read_revision(update.new_revision).unwrap();
        assert_step_preserved(&document, &source);
        for axis in ["x", "y", "z", "yaw"]
        {
            assert_eq!(document["extensions"][key]["parts"][0][axis], source["extensions"][key]["parts"][0][axis]);
        }
    }
    assert_eq!(project.saved_revision(), revision);
    let saved = project.head();
    project.save(saved).unwrap();
    drop(project);

    let project = Project::open(&path).unwrap();
    assert_eq!(project.saved_revision(), saved);
    assert_eq!(project.history_status().undo_count, 3);
    let stored = project.read_revision(saved).unwrap();
    let part = &stored["extensions"][key]["parts"][0];
    assert_eq!(part["visible"], false);
    assert_eq!(part["include_in_export"], true);
    assert_eq!(part["include_in_em"], true);
    assert_step_preserved(&stored, &source);
}

/// @brief 검토되지 않은 원본·말단 변경과 잘못된 입력은 개정이나 영수증을 남기지 않는다.
#[test]
fn part_step_rejects_unreviewed_source_and_instance_changes()
{
    let folder = tempfile::tempdir().unwrap();
    let id = Uuid::from_u128(2103);
    let source = part_step_source(id);
    let mut project = Project::create(&folder.path().join("부품 입력 보호"), &source).unwrap();
    let revision = project.head();
    let mut token = part_step_edit(id, json!({"x":"14"}));
    token["step_token"] = json!(Uuid::new_v4());
    let mut add = part_step_edit(id, json!({
        "kind":"step", "name":"미검토 외부 물체",
        "scenario_id":source["extensions"][physical_setup::KEY]["active_scenario_id"],
    }));
    add["record_id"] = Value::Null;
    for edit in [
        token,
        add,
        part_step_edit(id, json!({"step":source["extensions"][physical_setup::KEY]["parts"][0]["step"]})),
        part_step_edit(id, json!({"yaw":"NaN"})),
        part_step_edit(id, json!({"scenario_id":Uuid::from_u128(9999)})),
        part_step_edit(id, json!({"include_in_export":"true"})),
    ]
    {
        assert!(project.preview_desktop_physical_setup(revision, &edit).is_err());
        assert!(project.apply_desktop_physical_setup(revision, Uuid::new_v4(), &edit).is_err());
    }
    let leaf = part_step_edit(id, json!({"instance_offsets":"1.1 2 0 0 0 0 90"}));
    assert!(matches!(project.preview_desktop_physical_setup(revision, &leaf), Err(Error::Unsupported(_))));
    assert!(matches!(project.apply_desktop_physical_setup(revision, Uuid::new_v4(), &leaf), Err(Error::Unsupported(_))));
    assert_eq!(project.head(), revision);
    assert_eq!(project.saved_revision(), revision);
    assert_eq!(project.history_status().undo_count, 0);
    assert!(project.state.receipts.is_empty());
    assert_eq!(project.read_revision(revision).unwrap(), source);
}

/// @brief 바이트와 저장된 해시가 다르면 원본을 다시 봉인하거나 위치 변경으로 덮지 않는다.
#[test]
fn part_step_integrity_failure_does_not_publish_placement()
{
    let folder = tempfile::tempdir().unwrap();
    let id = Uuid::from_u128(2104);
    let mut source = part_step_source(id);
    source["extensions"][physical_setup::KEY]["parts"][0]["step"]["sha256"] = json!("0".repeat(64));
    let mut project = Project::create(&folder.path().join("불일치 원본"), &source).unwrap();
    let revision = project.head();
    let edit = part_step_edit(id, json!({"x":"13", "yaw":"90"}));
    assert!(matches!(project.preview_desktop_physical_setup(revision, &edit), Err(Error::Integrity(_))));
    assert!(matches!(project.apply_desktop_physical_setup(revision, Uuid::new_v4(), &edit), Err(Error::Integrity(_))));
    assert_eq!(project.head(), revision);
    assert_eq!(project.saved_revision(), revision);
    assert_eq!(project.history_status().undo_count, 0);
    assert!(project.state.receipts.is_empty());
    assert_eq!(project.read_revision(revision).unwrap(), source);
}

/// @brief mm와 inch STEP을 임시 프로젝트에 봉인하고 OCCT가 반환한 고체와 환산을 검증한다.
#[test]
#[ignore = "TRACEWAVE_CAD_WORKER와 TRACEWAVE_STEP_PAIR에 독립적인 mm·inch 원본이 필요합니다."]
fn part_step_native_units_and_solids()
{
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use std::path::PathBuf;

    let worker = PathBuf::from(std::env::var_os("TRACEWAVE_CAD_WORKER").unwrap());
    let pair = PathBuf::from(std::env::var_os("TRACEWAVE_STEP_PAIR").unwrap());
    let temp = tempfile::tempdir().unwrap();
    let id = Uuid::from_u128(2106);
    for (name, unit, scale) in [("millimeter 이전 위치.step", "mm", 1.0), ("inch 이전 위치.step", "inch", 25.4)]
    {
        let bytes = std::fs::read(pair.join(name)).unwrap();
        let encoded = STANDARD.encode(&bytes);
        let chunks: Vec<_> = encoded.as_bytes().chunks(4096).map(|chunk| std::str::from_utf8(chunk).unwrap()).collect();
        let (step, _) = crate::cadrun::prepare_step(&json!(name), &json!(chunks)).unwrap();
        let mut source = part_step_source(id);
        source["extensions"][physical_setup::KEY]["parts"][0]["step"] = step.clone();
        let path = temp.path().join(unit);
        let mut project = Project::create(&path, &source).unwrap();
        let original = project.head();
        let report = project.inspect_desktop_part_step(original, id, &worker).unwrap();
        assert_eq!(report["name"], name);
        assert_eq!(report["sha256"], step["sha256"]);
        assert_eq!(report["source_length_unit"], unit);
        assert_eq!(report["source_to_mm"], scale);
        assert_eq!(report["unit"], "mm");
        assert_eq!(report["valid_brep"], true);
        assert!(report["solid_count"].as_u64().unwrap() > 0);
        assert_eq!(project.history_status().undo_count, 0);
        let command = Uuid::new_v4();
        let edit = part_step_edit(id, json!({"x":"13", "yaw":"90"}));
        let inspect = project.prepare_desktop_part_step(original, id, &worker).unwrap();
        let receipt = project.apply_desktop_physical_setup(original, command, &edit).unwrap();
        let revision = receipt.new_revision;
        let late = std::thread::spawn(inspect).join().unwrap().unwrap();
        assert_eq!(late["revision_id"], original.to_string());
        assert_eq!(late["record_id"], id.to_string());
        assert_eq!(late["sha256"], report["sha256"]);
        assert_ne!(late["revision_id"], revision.to_string());
        assert!(project.inspect_desktop_part_step(original, id, &worker).is_err());
        project.save(revision).unwrap();
        drop(project);

        let mut reopened = Project::open(&path).unwrap();
        assert_eq!(reopened.apply_desktop_physical_setup(original, command, &edit).unwrap(), receipt);
        let after = reopened.inspect_desktop_part_step(revision, id, &worker).unwrap();
        for key in ["sha256", "source_length_unit", "source_to_mm", "solid_count", "volume_mm3", "bbox_mm", "worker_sha256"]
        {
            assert_eq!(after[key], report[key]);
        }
        assert_eq!(reopened.saved_part_step(revision, id).unwrap().1, bytes);
        assert_eq!(reopened.read_revision(original).unwrap(), source);
        assert_eq!(reopened.head(), revision);
        assert_eq!(reopened.saved_revision(), revision);
        assert_eq!(reopened.history_status().undo_count, 1);
        println!("{} {} × {} · 고체 {}개 · 원본 {} · 작업자 {}", name, unit, scale, report["solid_count"],
            report["sha256"], report["worker_sha256"]);
    }
}
