//! @brief 봉인한 원본과 사용자 값을 유지하는 외부 물체 검토 절차를 확인한다.

use super::model::{Source, em_status};
use super::step_import::{initial_scenario, registration_changed, suggested_name};
use serde_json::{Value, json};
use std::path::PathBuf;
use tracewave_core::Project;
use uuid::Uuid;

/// @brief 시험별로 직접 만든 독립 프로젝트만 회수한다.
struct Folder(PathBuf);

impl Drop for Folder
{
    fn drop(&mut self)
    {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// @brief 코어 시험의 좌표점 1개짜리 Part 21 원문을 사용한다. 고체 검증에는 사용하지 않는다.
fn document() -> Value
{
    let mut document: Value = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json")).unwrap();
    let missing = document["stackup"][0]["z_min"].clone();
    let scenario = Uuid::from_u128(2100);
    let position = json!({
        "dimension":"length", "value_si":0.012, "display_unit":"mm",
        "status":"user_entered", "source_refs":["배치 원문"],
    });
    let chunk = concat!(
        "SVNPLTEwMzAzLTIxOwpIRUFERVI7CkZJTEVfREVTQ1JJUFRJT04oKCdQbGFjZW1lbnQgbWV0YWRhdGEnKSwnMjsxJyk7",
        "CkZJTEVfTkFNRSgnc2FtcGxlLnN0cCcsJzIwMjYtMDEtMDFUMDA6MDA6MDAnLCgnVHJhY2VXYXZlJyksKCdUcmFjZVdh",
        "dmUnKSwnZml4dHVyZScsJ2ZpeHR1cmUnLCcnKTsKRklMRV9TQ0hFTUEoKCdBVVRPTU9USVZFX0RFU0lHTicpKTsKRU5E",
        "U0VDOwpEQVRBOwojMT1DQVJURVNJQU5fUE9JTlQoJycsKDAuLDAuLDAuKSk7CkVORFNFQzsKRU5ELUlTTy0xMDMwMy0yMTsK",
    );
    document["extensions"]["rfad.physical_setup"] = json!({
        "schema":"rfad.physical-setup/0.1", "active_scenario_id":scenario, "stack":null,
        "surfaces":[], "scenarios":[{"id":scenario, "name":"원래 환경", "source_refs":[]}],
        "parts":[{
            "id":Uuid::from_u128(2101), "scenario_id":scenario, "name":"기존 물체", "kind":"step",
            "x":position, "y":position, "z":missing,
            "yaw":{"value_si":0.0, "dimension":"angle", "display_unit":"deg",
                "status":"user_entered", "source_refs":["배치 원문"]},
            "width":missing, "height":missing, "depth":missing, "material_id":null,
            "visible":true, "include_in_export":false, "include_in_em":false, "source_refs":["설계 기록"],
            "step":{"name":"원본.stp", "chunks":[chunk],
                "sha256":"870d7324fc84e8978fd87f563b8fe57f242ecc52ff67388885c61f9bd6977ed2"},
        }],
    });
    document
}

/// @brief 기존 입력과 과거 해석 자료가 있는 개정을 생성한다.
fn independent(document: &Value) -> (Folder, Project)
{
    let path = std::env::temp_dir().join(format!("tracewave-part-{}", Uuid::new_v4()));
    std::fs::create_dir(&path).unwrap();
    let folder = Folder(path);
    let project = Project::create(&folder.0.join("project"), document).unwrap();
    (folder, project)
}

/// @brief 미정은 유지하며 이동과 회전, 개별 포함 상태를 저장한 뒤 같은 명령을 다시 보낸다.
#[test]
fn placement_keeps_original_step_missing_values_and_single_receipt()
{
    let original = document();
    let (folder, mut project) = independent(&original);
    let source = Source::open(&project, None).unwrap();
    assert_eq!(source.id, Some(Uuid::from_u128(2101)));
    assert_eq!(source.fields.pose, ["12", "12", "", "0"]);
    assert_eq!(em_status(&source.report), "사용자 설정으로 해석 제외");
    let mut fields = source.fields.clone();
    fields.pose[0] = "13".to_owned();
    fields.pose[3] = "-90".to_owned();
    fields.flags = [false, true, true];
    assert!(source.review(&project, fields.clone()).is_err());
    fields.reason = "기구 배치 확인".to_owned();
    let review = source.review(&project, fields.clone()).unwrap();
    let refreshed = source.review(&project, fields.clone()).unwrap();
    assert_ne!(review.command, refreshed.command);
    assert!(em_status(&review.report).contains("지원하지 않는 물체"));
    assert_eq!(project.head(), source.revision);
    let mut stale = fields.clone();
    stale.flags[0] = true;
    assert!(review.apply(&mut project, &stale).is_err());
    assert_eq!(project.history_status().undo_count, 0);
    let receipt = review.apply(&mut project, &fields).unwrap();
    assert_eq!(project.saved_revision(), source.revision);
    assert!(Source::open(&project, source.id).is_err());
    project.save(receipt.new_revision).unwrap();
    drop(project);

    let mut reopened = Project::open(&folder.0.join("project")).unwrap();
    assert_eq!(review.apply(&mut reopened, &fields).unwrap(), receipt);
    assert_eq!(reopened.history_status().undo_count, 1);
    let stored = Source::open(&reopened, source.id).unwrap();
    assert_eq!(stored.fields.pose, fields.pose);
    assert_eq!(stored.fields.flags, fields.flags);
    let updated = reopened.read_revision(receipt.new_revision).unwrap();
    let path = "/extensions/rfad.physical_setup/parts/0";
    let before = original.pointer(path).unwrap();
    let after = updated.pointer(path).unwrap();
    for key in ["id", "scenario_id", "step", "y", "z", "width", "height", "depth"]
    {
        assert_eq!(before[key], after[key]);
    }
    assert_eq!(after["x"]["source_refs"][0], "배치 원문");
    assert_eq!(updated["extensions"]["rfad.network-library"], original["extensions"]["rfad.network-library"]);
    assert_eq!(reopened.read_revision(source.revision).unwrap(), original);
}

/// @brief 활성화되지 않은 환경을 열어도 선택 상태와 제외 판정을 변경하지 않는다.
#[test]
fn inactive_part_cannot_be_mistaken_for_solver_input()
{
    let mut original = document();
    original["extensions"]["rfad.physical_setup"]["active_scenario_id"] = Value::Null;
    let (_folder, project) = independent(&original);
    let source = Source::open(&project, None).unwrap();
    assert!(em_status(&source.report).contains("비활성"));
    let mut fields = source.fields.clone();
    fields.flags[2] = true;
    fields.reason = "물체의 해석 설정 확인".to_owned();
    let review = source.review(&project, fields).unwrap();
    assert!(em_status(&review.report).contains("비활성"));
    drop(review);
    assert_eq!(project.read_revision(project.head()).unwrap(), original);
    assert_eq!(project.history_status().undo_count, 0);
}

/// @brief 빈 목록을 신규 생성이나 기존 물체로 해석하지 않는다.
#[test]
fn empty_part_list_prevents_edit()
{
    let original: Value = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json")).unwrap();
    let (_folder, project) = independent(&original);
    let source = Source::open(&project, None).unwrap();
    assert!(source.id.is_none());
    assert!(source.review(&project, source.fields.clone()).is_err());
    assert_eq!(project.head(), project.saved_revision());
}

/// @brief 같은 이름의 설치 환경을 임의로 고르거나 선택한 환경을 활성화하지 않는다.
#[test]
fn step_registration_keeps_scenario_identity()
{
    let first = Uuid::from_u128(2100);
    let second = Uuid::from_u128(2102);
    let mut report = json!({"active_scenario_id":null, "records":{"scenario":[]}});
    assert_eq!(initial_scenario(&report), None);
    report["records"]["scenario"] = json!([{"id":first, "name":"환경"}]);
    assert_eq!(initial_scenario(&report), Some(first));
    report["records"]["scenario"].as_array_mut().unwrap().push(json!({"id":second, "name":"환경"}));
    assert_eq!(initial_scenario(&report), None);
    report["active_scenario_id"] = json!(second);
    assert_eq!(initial_scenario(&report), Some(second));
    assert_eq!(report["active_scenario_id"], json!(second));
    assert_eq!(suggested_name(&json!({"name":"한글 물체.원본.STP"})), "한글 물체.원본");
}

/// @brief 자동 추천한 값만 그대로면 곧바로 취소하고 이름·사유·시나리오 변경은 각각 보호한다.
#[test]
fn step_cancel_protects_name_reason_and_scenario_separately()
{
    let first = Uuid::from_u128(2100);
    let second = Uuid::from_u128(2102);
    let mut source = json!({
        "active_scenario_id": first,
        "records": {"scenario": [{"id": first, "name": "환경"}, {"id": second, "name": "환경"}]}
    });
    let proof = json!({"name": "검수.원본.stp"});
    let changed = |name: &str, reason: &str, scenario| registration_changed(&source, &proof, name, reason, scenario);
    assert!(!changed("검수.원본", "", Some(first)));
    assert!(changed("", "", Some(first)));
    assert!(changed("검수.원본 ", "", Some(first)));
    assert!(changed("검수.원본", " ", Some(first)));
    assert!(changed("검수.원본", "장착 위치 확인", Some(first)));
    assert!(changed("검수.원본", "", Some(second)));
    source["active_scenario_id"] = Value::Null;
    assert!(!registration_changed(&source, &proof, "검수.원본", "", None));
    assert!(registration_changed(&source, &proof, "검수.원본", "", Some(first)));
}

/// @brief 저장된 물체가 전혀 없어도 환경이 있으면 새 STEP을 검토할 수 있다.
#[test]
fn empty_part_list_retains_installation_choices()
{
    let mut original = document();
    original["extensions"]["rfad.physical_setup"]["parts"] = json!([]);
    let (_folder, project) = independent(&original);
    let source = Source::open(&project, None).unwrap();
    assert!(source.id.is_none());
    assert_eq!(initial_scenario(&source.report), Some(Uuid::from_u128(2100)));
    assert_eq!(project.read_revision(project.head()).unwrap(), original);
}

/// @brief 미정 수량과 원문 표기, 회전 단위 및 세 가지 포함 조건을 독립적으로 대조한다.
#[test]
fn pending_placement_keeps_raw_values_units_and_separate_flags()
{
    let (_folder, project) = independent(&document());
    let source = Source::open(&project, None).unwrap();
    let mut draft = source.fields.clone();
    draft.reason = "사유만 입력".to_owned();
    assert!(source.comparisons(&draft).is_empty());
    draft.pose = ["12".into(), "".into(), "0".into(), "-4.50e1".into()];
    draft.flags = [false, true, true];
    let expected = [
        ("Y (mm)", "12", "미정 (빈칸)"),
        ("Z (mm)", "미정", "0"),
        ("Z축 회전 (°)", "0", "-4.50e1"),
        ("3D 표시", "켜짐", "꺼짐"),
        ("STEP 출력 포함", "꺼짐", "켜짐"),
        ("해석 포함", "꺼짐", "켜짐"),
    ];
    assert_eq!(source.comparisons(&draft), expected.map(|(name, old, input)|
        (name.to_owned(), old.to_owned(), input.to_owned())));
    draft.pose[1] = "-".into();
    draft.pose[2] = "미정".into();
    let rows = source.comparisons(&draft);
    assert_eq!(rows[0].2, "미정 (-)");
    assert_eq!(rows[1].2, "“미정” (직접 입력)");
    assert_eq!(project.saved_revision(), project.head());
}

/// @brief 동명 물체가 있어도 사용자가 고른 목적지의 ID와 저장한 이름을 표시한다.
#[test]
fn pending_placement_uses_destination_identity()
{
    use super::Departure;
    let (_folder, project) = independent(&document());
    let mut source = Source::open(&project, None).unwrap();
    let next = Uuid::from_u128(2102);
    let other = Uuid::from_u128(2103);
    source.report["records"]["part"] = json!([
        {"id":source.id, "name":"기존 물체"},
        {"id":next, "name":"기존 물체"},
        {"id":other, "name":"외함"},
    ]);
    assert_eq!(source.destination(Departure::Select(next)), format!("전환할 물체  기존 물체 · {next}"));
    assert_eq!(source.destination(Departure::Select(other)), format!("전환할 물체  외함 · {other}"));
    assert_eq!(source.destination(Departure::Design), "설계로 돌아가기");
    assert_eq!(source.destination(Departure::Reset), "현재 물체의 저장값 복원");
    assert_eq!(source.destination(Departure::Window), "본창 닫기");
}

/// @brief 같은 목적지를 두 번 열어도 지난 확인을 현재 폐기 명령으로 인식하지 않는다.
#[test]
fn renewed_departure_is_independent_even_for_the_same_object()
{
    use super::departure::Confirmation;
    let destination = super::Departure::Select(Uuid::from_u128(2102));
    let first = Confirmation::new(destination);
    let second = Confirmation::new(destination);
    let mut pending = Some(second);
    assert!(first.consume(&mut pending).is_none());
    assert!(pending == Some(second));
    assert!(second.consume(&mut pending) == Some(destination));
    assert!(second.consume(&mut pending).is_none());
}

/// @brief 음수 좌표, 빈칸과 미정 기호를 숫자로 쓸 수 없는 회전값과 구분한다.
#[test]
fn invalid_rotation_focus_skips_missing_and_negative_coordinates()
{
    let mut fields = super::model::Fields
    {
        pose: ["-5", "", "-", "-22.5000"].map(str::to_owned),
        ..Default::default()
    };
    assert_eq!(fields.invalid_pose(), None);
    for value in ["NaN", "inf", "1e999", "회전"]
    {
        fields.pose[3] = value.to_owned();
        assert_eq!(fields.invalid_pose(), Some(3));
    }
}
