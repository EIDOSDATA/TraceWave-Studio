//! @brief 시나리오 선택과 활성화, 과거 해석 조건 보존을 검증한다.

use super::*;

/// @brief 같은 이름의 두 설치 환경을 ID로 구분하고 미정 수량과 사용자 제외 상태를 남긴다.
fn activation_source() -> Value
{
    let mut document = initial();
    let first = Uuid::from_u128(101);
    let second = Uuid::from_u128(102);
    document["extensions"][physical_setup::KEY] = json!({
        "schema": physical_setup::PROFILE,
        "active_scenario_id": first,
        "stack": null,
        "surfaces": [],
        "parts": [],
        "scenarios": [
            {"id": first, "name": "설치 환경", "source_refs": ["설치 도면 A"]},
            {"id": second, "name": "설치 환경", "source_refs": ["설치 도면 B"]},
        ],
    });
    for (section, changes) in [
        ("surface", json!({"name": "공통 표면층", "offset": "0", "include_in_em": false})),
        ("part", json!({"name": "참고 상자", "scenario_id": first, "x": "1.25", "include_in_em": false})),
        ("part", json!({"name": "후보 상자", "scenario_id": second, "visible": false,
            "kind": "box", "include_in_export": true, "include_in_em": true})),
    ]
    {
        let input = json!({
            "section": section, "record_id": null, "operation": "set",
            "changes": changes, "reason": "시나리오별 원본 보존", "step_token": null,
        });
        let cad = StepAdmission
        {
            reviewed: None,
            worker: None,
            busy: false,
        };
        document = physical_setup::prepare(&document, &input, cad).unwrap().document;
    }
    document
}

/// @brief 비어 있는 선택값은 기준 PCB로 복귀하는 명시적 요청이다.
fn activation_edit(selected: &str) -> Value
{
    json!({
        "section": "activation",
        "record_id": null,
        "operation": "set",
        "changes": {"active_scenario_id": selected},
        "reason": "설치 환경의 영향 비교",
    })
}

/// @brief 후보 검토와 취소는 개정을 만들지 않으며 외부 물체의 제외 판정은 선택한 환경만 따른다.
#[test]
fn activation_preview_separates_selection_from_current_scenario()
{
    let folder = tempfile::tempdir().unwrap();
    let source = activation_source();
    let project = Project::create(&folder.path().join("환경 선택"), &source).unwrap();
    let revision = project.head();
    let current = project.desktop_physical_setup(revision, "activation", None, false).unwrap();
    let setup = &source["extensions"][physical_setup::KEY];
    let choices = &current["fields"][0]["choices"];
    assert_eq!(current["fields"][0]["key"], "active_scenario_id");
    assert_eq!(choices[0], json!({"value": "", "label": "기준 PCB"}));
    assert_eq!(choices[1]["label"], choices[2]["label"]);
    assert_ne!(choices[1]["value"], choices[2]["value"]);
    assert_eq!(current["active_scenario_id"], choices[1]["value"]);
    assert_eq!(current["condition_status"], "project_conditions_unconfirmed");
    let surface = json!({"section": "surface", "id": setup["surfaces"][0]["id"], "reason": "excluded_by_user"});
    let part = |scenario: &Value|
    {
        setup["parts"].as_array().unwrap().iter().find(|row| &row["scenario_id"] == scenario).unwrap()["id"].clone()
    };
    assert_eq!(current["em_status"], json!([
        surface,
        {"section": "part", "id": part(&choices[1]["value"]), "reason": "excluded_by_user"},
    ]));
    let selected = project.desktop_scenario_selection(revision, Some(Uuid::from_u128(102))).unwrap();
    assert_eq!(selected["active_scenario_id"], choices[1]["value"]);
    assert_eq!(selected["selected_scenario_id"], choices[2]["value"]);
    assert_eq!(selected["parts"].as_array().unwrap().len(), 1);
    assert_eq!(selected["parts"][0]["name"], "후보 상자");
    assert_eq!(selected["parts"][0]["visible"], false);
    assert_eq!(selected["parts"][0]["include_in_export"], true);
    assert_eq!(selected["parts"][0]["include_in_em"], true);
    assert_eq!(selected["source_refs"], json!(["설치 도면 B"]));
    let pcb = project.desktop_scenario_selection(revision, None).unwrap();
    assert_eq!(pcb["parts"], json!([]));
    assert_eq!(pcb["em_status"], json!([surface]));
    assert!(project.desktop_scenario_selection(revision, Some(Uuid::new_v4())).is_err());
    let edit = activation_edit(choices[2]["value"].as_str().unwrap());
    let preview = project.preview_desktop_physical_setup(revision, &edit).unwrap();
    assert_eq!(preview["active_scenario_id"], choices[2]["value"]);
    assert_eq!(preview["fields"][0]["value"], choices[2]["value"]);
    assert_eq!(preview["condition_status"], current["condition_status"]);
    assert_eq!(preview["em_status"], selected["em_status"]);
    assert_eq!(preview["em_status"], json!([
        surface,
        {"section": "part", "id": part(&choices[2]["value"]), "reason": "unsupported_in_profile"},
    ]));
    let board = project.preview_desktop_physical_setup(revision, &activation_edit("")).unwrap();
    assert_eq!(board.get("active_scenario_id"), Some(&Value::Null));
    assert_eq!(board["fields"][0]["value"], "");
    assert_eq!(board["em_status"], json!([surface]));
    assert_eq!(project.desktop_physical_setup(revision, "activation", None, false).unwrap(), current);
    assert_eq!(project.read_revision(revision).unwrap(), source);
    assert_eq!(project.head(), revision);
    assert_eq!(project.saved_revision(), revision);
    assert_eq!(project.history_status().undo_count, 0);
    assert!(project.state.receipts.is_empty());
    assert!(project.state.epoch.is_none());
}

/// @brief 현재 환경 재선택, 없는 ID, 목록 제거와 잘못된 선택값을 검토와 적용 양쪽에서 거절한다.
#[test]
fn activation_rejects_invalid_changes_without_revision()
{
    let folder = tempfile::tempdir().unwrap();
    let source = activation_source();
    let mut project = Project::create(&folder.path().join("환경 오류"), &source).unwrap();
    let revision = project.head();
    let active = source["extensions"][physical_setup::KEY]["active_scenario_id"].as_str().unwrap();
    let mut remove = activation_edit("");
    remove["operation"] = json!("remove");
    remove["changes"] = json!({});
    let mut null_selection = activation_edit("");
    null_selection["changes"]["active_scenario_id"] = Value::Null;
    let mut wrong_record = activation_edit("");
    wrong_record["record_id"] = json!(active);
    let mut no_reason = activation_edit("");
    no_reason["reason"] = json!("  ");
    for edit in [
        activation_edit(active), activation_edit(&Uuid::new_v4().to_string()),
        remove, null_selection, wrong_record, no_reason,
    ]
    {
        assert!(project.preview_desktop_physical_setup(revision, &edit).is_err());
        assert!(project.apply_desktop_physical_setup(revision, Uuid::new_v4(), &edit).is_err());
    }
    assert_eq!(project.head(), revision);
    assert_eq!(project.saved_revision(), revision);
    assert_eq!(project.history_status().undo_count, 0);
    assert_eq!(project.read_revision(revision).unwrap(), source);
}

/// @brief 기준 PCB로 저장하고 다시 연 뒤 같은 명령을 재전송하고 원래 환경과 해석 입력을 복원한다.
#[test]
fn activation_round_trip_preserves_saved_conditions_and_prior_results()
{
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("활성 환경 왕복");
    let mut project = Project::create(&path, &activation_source()).unwrap();
    let settings = json!({
        "frequency_hz": {"start": 2.3e9, "stop": 2.5e9, "count": 31},
        "grid_mm": 1.0, "air_padding_mm": 20.0, "curve_tolerance_mm": 0.05,
        "max_timesteps": 12000, "end_criterion": 1e-5,
    });
    let condition = project.create_desktop_solver_condition(
        project.head(), Uuid::new_v4(), "전환 전 설치 조건", &settings,
    ).unwrap();
    let original = condition.new_revision;
    project.save(original).unwrap();
    let source = project.read_revision(original).unwrap();
    let key = physical_setup::KEY;
    let active = source["extensions"][key]["active_scenario_id"].as_str().unwrap();
    let before = project.desktop_saved_solver_conditions(original).unwrap();
    assert_eq!(before["saved"][0]["settings"], settings);
    assert_eq!(before["saved"][0]["design"], before["design"]);
    let history = project.history_status().undo_count;
    let edit = activation_edit("");
    let command = Uuid::new_v4();
    let preview = project.preview_desktop_physical_setup(original, &edit).unwrap();
    let receipt = project.apply_desktop_physical_setup(original, command, &edit).unwrap();
    let board = receipt.new_revision;
    assert_eq!(project.head(), board);
    assert_eq!(project.saved_revision(), original);
    assert_eq!(project.desktop_saved_solver_conditions(original).unwrap(), before);
    assert_eq!(project.desktop_physical_setup(board, "activation", None, false).unwrap()["em_status"], preview["em_status"]);
    assert!(project.preview_desktop_physical_setup(original, &edit).is_err());
    let mut expected = source["extensions"].clone();
    expected[key]["active_scenario_id"] = Value::Null;
    assert_eq!(project.read_revision(board).unwrap()["extensions"], expected);
    project.save(board).unwrap();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.saved_revision(), board);
    assert_eq!(project.apply_desktop_physical_setup(original, command, &edit).unwrap(), receipt);
    let restore = activation_edit(active);
    assert!(project.apply_desktop_physical_setup(original, command, &restore).is_err());
    assert!(project.apply_desktop_physical_setup(original, Uuid::new_v4(), &restore).is_err());
    assert_eq!(project.history_status().undo_count, history + 1);
    let after = project.desktop_saved_solver_conditions(board).unwrap();
    assert_eq!(after["design"]["installation_label"], "기판 단독");
    assert_ne!(after["design"]["installation_sha256"], before["design"]["installation_sha256"]);
    assert_eq!(after["design"]["ports_sha256"], before["design"]["ports_sha256"]);
    assert_eq!(after["saved"], before["saved"]);
    assert_eq!(project.read_revision(original).unwrap(), source);

    let activated = project.apply_desktop_physical_setup(board, Uuid::new_v4(), &restore).unwrap().new_revision;
    assert_eq!(project.saved_revision(), board);
    project.save(activated).unwrap();
    let restored = project.desktop_saved_solver_conditions(activated).unwrap();
    assert_eq!(restored["design"], before["design"]);
    assert_eq!(restored["saved"], before["saved"]);
    assert_eq!(project.read_revision(activated).unwrap()["extensions"], source["extensions"]);
    let undone = project.undo(&history_request(activated)).unwrap();
    assert_eq!(project.read_revision(undone.new_revision).unwrap()["extensions"], expected);
    let redone = project.redo(&history_request(undone.new_revision)).unwrap();
    assert_eq!(project.read_revision(redone.new_revision).unwrap()["extensions"], source["extensions"]);
    assert_eq!(project.saved_revision(), activated);
    assert_eq!(project.read_revision(original).unwrap(), source);
}
