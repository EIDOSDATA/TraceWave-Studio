//! @brief 설치 조건의 미정값, 출처, 단위와 복원 이력을 검증한다.

use super::*;
use crate::HistoryRequest;
use crate::physical_setup::{self, PROFILE, StepAdmission};

mod compatibility;

const FIRST: Uuid = Uuid::from_u128(101);
const SECOND: Uuid = Uuid::from_u128(102);
const REASON: &str = "시나리오별 사용자 명시 입력";

/// @brief 명칭이 같은 두 기존 시나리오와 미정 위치의 외부 물체, 이전 S11 원문을 준비한다.
fn source() -> Value
{
    let mut document: Value = serde_json::from_slice(include_bytes!("../../../tests/fixtures/initial.json")).unwrap();
    document["extensions"][KEY] = json!({
        "schema": PROFILE, "active_scenario_id": FIRST, "stack": null, "surfaces": [], "parts": [],
        "scenarios": [
            {"id": FIRST, "name": "케이스 배치 검토", "source_refs": ["원본 도면 1"]},
            {"id": SECOND, "name": "케이스 배치 검토", "source_refs": ["원본 도면 2"]},
        ],
    });
    let part = json!({
        "section": "part", "record_id": null, "operation": "set", "step_token": null,
        "reason": "외부 케이스 배치",
        "changes": {
            "name": "참고용 케이스", "kind": "box", "scenario_id": FIRST,
            "x": "1.25", "visible": true, "include_in_em": false, "include_in_export": true,
        },
    });
    physical_setup::prepare(&document, &part, StepAdmission
    {
        reviewed: None,
        worker: None,
        busy: false,
    }).unwrap().document
}

/// @brief 명시한 온도 및 실장 조건과 미정 습도 및 교정 조건을 함께 다룬다.
fn change() -> Value
{
    json!({
        "environment": "실내 / 수동 케이스",
        "orientation": "기판 윗면 +Z",
        "temperature": {"number": 23.5, "unit": "degC"},
        "humidity": null,
        "fabrication_mounting": "급전 커넥터 수평 실장",
    })
}

/// @brief 한 칸에서 얻는 판정과 설치 조건 변경 명령의 판정을 같은 입력으로 대조한다.
#[test]
fn field_checks_agree_with_saved_condition_validation()
{
    let document = source();
    for (key, value, allowed) in [
        ("temperature", json!({"number": -273.15, "unit": "degC"}), true),
        ("temperature", json!({"number": -273.16, "unit": "degC"}), false),
        ("humidity", json!({"number": 0, "unit": "%"}), true),
        ("humidity", json!({"number": 100, "unit": "%"}), true),
        ("humidity", json!({"number": 100.01, "unit": "%"}), false),
        ("humidity", json!({"number": -0.01, "unit": "%"}), false),
        ("humidity", json!({"number": 0, "unit": "degC"}), false),
        ("humidity", Value::Null, true),
        ("orientation", json!("  "), false),
        ("orientation", json!("기판 윗면 +Z"), true),
        ("name", json!("가".repeat(128)), true),
        ("name", json!("가".repeat(129)), false),
        ("reason", json!("나".repeat(512)), true),
        ("reason", json!("나".repeat(513)), false),
        ("unknown", Value::Null, false),
    ]
    {
        let mut input = json!({"record_id": FIRST, "changes": {"environment": "실내"}, "reason": REASON});
        if key == "reason"
        {
            input["reason"] = value.clone();
        }
        else
        {
            input["changes"][key] = value.clone();
        }
        let checked = Project::check_desktop_installation_field(key, &value);
        assert_eq!(checked.is_ok(), allowed, "{key} {value}");
        assert_eq!(prepare(&document, &input).is_ok(), allowed, "{key} {value}");
    }
}

/// @brief 설치 환경 원본의 이력을 한 단계 이동한다.
fn history(expected_revision: Uuid) -> HistoryRequest
{
    HistoryRequest
    {
        expected_revision,
        command_id: Uuid::new_v4(),
        request_key: Uuid::new_v4(),
    }
}

/// @brief 미정은 값을 생성하지 않으며 필요한 조건만 진단한다. 검토 취소는 기록을 남기지 않는다.
#[test]
fn legacy_conditions_and_cancel_are_read_only()
{
    let folder = tempfile::tempdir().unwrap();
    let original = source();
    let project = Project::create(&folder.path().join("사본 검토"), &original).unwrap();
    let head = project.head();
    let old = project.desktop_installation_conditions(head, FIRST, &[]).unwrap();
    assert_eq!(old["missing"].as_array().unwrap().len(), FIELDS.len());
    assert_eq!(old["missing_required"], json!([]));
    assert_eq!(old["fields"][2]["value"], Value::Null);
    assert_eq!(old["fields"][2]["status"], "missing");
    assert_eq!(old["fields"][2]["unit"], "degC");
    assert_eq!(old["fields"][3]["unit"], "%");
    assert!(project.desktop_installation_conditions(head, FIRST, &["unknown"]).is_err());
    let preview = project.preview_desktop_installation_conditions(
        head, SECOND, &change(), REASON, &["temperature", "humidity"],
    ).unwrap();
    assert_eq!(preview["missing"], json!(["humidity", "measurement_calibration"]));
    assert_eq!(preview["missing_required"], json!(["humidity"]));
    assert_eq!(preview["active_scenario_id"], json!(FIRST));
    assert_eq!(preview["record_id"], json!(SECOND));
    assert_eq!(preview["fields"][2]["value"], change()["temperature"]);
    assert_eq!(preview["condition_status"], "project_conditions_unconfirmed");
    assert_eq!(project.read_revision(head).unwrap(), original);
    assert_eq!(project.head(), head);
    assert_eq!(project.saved_revision(), head);
    assert_eq!(project.history_status().undo_count, 0);
}

/// @brief 잘못된 단위, 범위, 출처, 필드 및 비어 있는 변경은 검토와 적용 모두에서 차단한다.
#[test]
fn invalid_conditions_do_not_publish_a_revision()
{
    let folder = tempfile::tempdir().unwrap();
    let original = source();
    let mut project = Project::create(&folder.path().join("입력 거절"), &original).unwrap();
    let rev = project.head();
    for changes in [
        json!({"temperature": {"number": -273.151, "unit": "degC"}}),
        json!({"temperature": {"number": 300, "unit": "K"}}),
        json!({"temperature": {"number": "NaN", "unit": "degC"}}),
        json!({"humidity": {"number": 100.01, "unit": "%"}}),
        json!({"humidity": {"number": -0.001, "unit": "%"}}),
        json!({"humidity": {"number": 50, "unit": "%", "origin": "원문"}}),
        json!({"humidity": 30}), json!({"humidity": null}),
        json!({"orientation": "   "}), json!({"name": ""}),
        json!({"environment": "a".repeat(513)}), json!({"active_scenario_id": SECOND}),
        json!({"source_refs": []}), json!({"temperature": null, "unknown": null}), json!({}),
    ]
    {
        assert!(project.preview_desktop_installation_conditions(rev, FIRST, &changes, REASON, &[]).is_err());
        assert!(project.apply_desktop_installation_conditions(rev, Uuid::new_v4(), FIRST, &changes, REASON).is_err());
    }
    assert!(project.apply_desktop_installation_conditions(rev, Uuid::new_v4(), FIRST, &change(), " ").is_err());
    assert!(project.apply_desktop_installation_conditions(rev, Uuid::new_v4(), Uuid::new_v4(), &change(), REASON).is_err());
    assert_eq!(project.head(), rev);
    assert_eq!(project.saved_revision(), rev);
    assert_eq!(project.history_status().undo_count, 0);
    assert_eq!(project.read_revision(rev).unwrap(), original);
}

/// @brief 경계값과 명시적 삭제를 구분하고 부분 편집 시 나머지 조건과 출처를 유지한다.
#[test]
fn unit_boundaries_and_clear_preserve_provenance()
{
    let mut document = source();
    for humidity in [0, 100]
    {
        let edit = json!({
            "record_id": FIRST, "reason": REASON, "changes": {
                "temperature": {"number": -273.15, "unit": "degC"},
                "humidity": {"number": humidity, "unit": "%"},
                "measurement_calibration": "교정 기준면은 원문 참조",
            },
        });
        document = prepare(&document, &edit).unwrap().document;
        let fields = &document["extensions"][EXTENSION][FIRST.to_string()];
        assert_eq!(fields["humidity"]["value"]["number"], humidity);
        assert_eq!(fields["temperature"]["source_refs"].as_array().unwrap().len(), 1);
    }
    let reset = json!({"record_id": FIRST, "reason": "온도 원문 철회", "changes": {"temperature": null}});
    let edited = prepare(&document, &reset).unwrap().document;
    let before = &document["extensions"][EXTENSION][FIRST.to_string()];
    let after = &edited["extensions"][EXTENSION][FIRST.to_string()];
    assert_eq!(after["humidity"], before["humidity"]);
    assert_eq!(after["measurement_calibration"], before["measurement_calibration"]);
    assert_eq!(after["temperature"]["source_refs"].as_array().unwrap().len(), 2);
    assert_eq!(review(&edited, FIRST, &["temperature"]).unwrap()["missing_required"], json!(["temperature"]));
    assert!(prepare(&edited, &reset).is_err());
    let mut corrupt = after.clone();
    corrupt["humidity"]["value"]["unit"] = json!("mm");
    assert!(validation::check_fields(&corrupt).is_err());
    let mut previous = document.clone();
    previous["schema_version"] = json!("rfad.project/0.5");
    assert!(prepare(&previous, &reset).is_err());
}

/// @brief 공개 물리 구성의 입력과 조회는 기존 이름 필드만 다루고 새 조건은 그대로 유지한다.
#[test]
fn public_scenario_shape_is_unchanged()
{
    let mut document = source();
    let setup = json!({"record_id": FIRST, "reason": REASON, "changes": change()});
    document = prepare(&document, &setup).unwrap().document;
    let view = physical_setup::read(&document, Section::Scenario, Some(FIRST), false).unwrap();
    assert_eq!(view["fields"].as_array().unwrap().len(), 1);
    assert_eq!(view["fields"][0]["key"], "name");
    assert_eq!(view["condition_status"], "project_conditions_unconfirmed");
    let cad = || StepAdmission
    {
        reviewed: None,
        worker: None,
        busy: false,
    };
    let mut public = json!({
        "section": "scenario", "record_id": FIRST, "operation": "set", "step_token": null,
        "changes": change(), "reason": "기존 공개 요청",
    });
    assert!(physical_setup::prepare(&document, &public, cad()).is_err());
    public["changes"] = json!({"name": "기존 계약의 이름 변경"});
    let renamed = physical_setup::prepare(&document, &public, cad()).unwrap().document;
    assert!(renamed["extensions"][KEY]["scenarios"][0].get(CONDITIONS).is_none());
    assert_eq!(renamed["extensions"][EXTENSION], document["extensions"][EXTENSION]);
}

/// @brief 저장·재열기·재전송과 보존 ZIP 복원 후 취소·다시 실행까지 원본과 과거 결과를 대조한다.
#[test]
fn installation_conditions_round_trip_and_archive_history()
{
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("사용자 입력 보존");
    let original = source();
    let mut project = Project::create(&path, &original).unwrap();
    let first = project.head();
    let design = project.desktop_saved_solver_conditions(first).unwrap()["design"].clone();
    let command = Uuid::new_v4();
    let receipt = project.apply_desktop_installation_conditions(first, command, FIRST, &change(), REASON).unwrap();
    let revision = receipt.new_revision;
    assert_eq!(receipt.changed_ids, vec![FIRST]);
    assert_eq!(receipt.invalidation_set, Some(invalidation(false)));
    assert_eq!(project.saved_revision(), first);
    assert!(project.preview_desktop_installation_conditions(first, FIRST, &change(), REASON, &[]).is_err());
    let stored = project.read_revision(revision).unwrap();
    let mut expected = original["extensions"].clone();
    expected[KEY]["scenarios"][0] = stored["extensions"][KEY]["scenarios"][0].clone();
    expected[EXTENSION] = stored["extensions"][EXTENSION].clone();
    assert_eq!(stored["extensions"], expected);
    assert_eq!(stored["environment"], original["environment"]);
    assert_eq!(stored["measurement_sets"], original["measurement_sets"]);
    assert_eq!(stored["materials"], original["materials"]);
    let selected = &stored["extensions"][KEY]["scenarios"][0];
    assert_eq!(selected["source_refs"][0], "원본 도면 1");
    let fields = &stored["extensions"][EXTENSION][FIRST.to_string()];
    assert_eq!(fields["environment"]["value"], change()["environment"]);
    assert!(fields.get("humidity").is_none());
    let (forward, reverse) = physical_setup::archive_commands(&original, &stored, &[FIRST], false).unwrap();
    assert_eq!(forward["type"], archive::COMMAND);
    assert_eq!(forward["payload"]["conditions"], *fields);
    assert_eq!(reverse["payload"].get("conditions"), Some(&Value::Null));
    assert_eq!(forward["payload"]["record"], *selected);
    assert_eq!(reverse["payload"]["record"], original["extensions"][KEY]["scenarios"][0]);
    project.save(revision).unwrap();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.saved_revision(), revision);
    assert_eq!(project.apply_desktop_installation_conditions(first, command, FIRST, &change(), REASON).unwrap(), receipt);
    assert!(project.apply_desktop_installation_conditions(first, command, SECOND, &change(), REASON).is_err());
    assert!(project.apply_desktop_installation_conditions(first, Uuid::new_v4(), FIRST, &change(), REASON).is_err());
    assert!(project.apply_desktop_installation_conditions(revision, Uuid::new_v4(), FIRST, &change(), "사유만 수정").is_err());
    assert_eq!(project.history_status().undo_count, 1);
    assert_eq!(project.read_revision(first).unwrap(), original);
    assert_eq!(project.read_revision(revision).unwrap(), stored);
    assert_eq!(project.desktop_saved_solver_conditions(revision).unwrap()["design"], design);
    let old = project.desktop_installation_conditions(first, FIRST, &["temperature"]).unwrap();
    let new = project.desktop_installation_conditions(revision, FIRST, &["temperature"]).unwrap();
    assert_eq!(old["missing_required"], json!(["temperature"]));
    assert_eq!(new["missing_required"], json!([]));

    let zip = folder.path().join("설치 원본.zip");
    let review = crate::preview_project_archive(&project, true).unwrap();
    crate::build_project_archive(&project, true, review["review_hash"].as_str().unwrap(), &zip).unwrap();
    let destination = folder.path().join("복원 사본");
    let target = crate::review_archive_for_restore(&zip, &destination).unwrap();
    crate::restore_project_archive(&zip, &destination, target["review_hash"].as_str().unwrap()).unwrap();
    let mut restored = Project::open(&destination).unwrap();
    assert_eq!(restored.saved_revision(), revision);
    assert_eq!(restored.read_revision(first).unwrap(), original);
    assert_eq!(restored.read_revision(revision).unwrap(), stored);
    let undo = restored.undo(&history(revision)).unwrap();
    assert_eq!(undo.changed_ids, vec![FIRST]);
    assert_eq!(restored.read_revision(undo.new_revision).unwrap()["extensions"], original["extensions"]);
    let redo = restored.redo(&history(undo.new_revision)).unwrap();
    assert_eq!(restored.read_revision(redo.new_revision).unwrap()["extensions"], stored["extensions"]);
    assert_eq!(restored.saved_revision(), revision);
    assert_eq!(restored.read_revision(first).unwrap(), original);

    restored.save(redo.new_revision).unwrap();
    let repacked = folder.path().join("설치 이력 재보존.zip");
    let review = crate::preview_project_archive(&restored, true).unwrap();
    crate::build_project_archive(&restored, true, review["review_hash"].as_str().unwrap(), &repacked).unwrap();
    let another = folder.path().join("실행 취소 이력 포함");
    let target = crate::review_archive_for_restore(&repacked, &another).unwrap();
    crate::restore_project_archive(&repacked, &another, target["review_hash"].as_str().unwrap()).unwrap();
    let copy = Project::open(&another).unwrap();
    assert_eq!(copy.saved_revision(), redo.new_revision);
    assert_eq!(copy.read_revision(undo.new_revision).unwrap()["extensions"], original["extensions"]);
    assert_eq!(copy.read_revision(redo.new_revision).unwrap()["extensions"], stored["extensions"]);
}
