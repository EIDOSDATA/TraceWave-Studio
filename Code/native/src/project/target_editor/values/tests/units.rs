//! @brief 목표 대역의 표시 단위 변경과 같은 숫자를 새 단위로 다시 지정한 요청을 구분한다.

use super::{Project, Uuid, Value, field, fs, json};

/// @brief 원래 수치와 출처가 있는 독립 프로젝트에 2~4 GHz 대역과 3000 MHz 기준점을 저장한다.
fn saved_band() -> (tempfile::TempDir, Project, Uuid)
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("대역 단위");
    let initial = serde_json::from_slice(include_bytes!("../../../../../tests/fixtures/initial.json")).unwrap();
    let mut project = Project::create(&path, &initial).unwrap();
    let values = json!({
        "name":"단위 대조", "sampling.kind":"linear", "sampling.count":"7",
        "band.start.mode":"value", "band.start.value":"2", "band.start.unit":"GHz",
        "band.end.mode":"value", "band.end.value":"4", "band.end.unit":"GHz",
        "band.reference.mode":"value", "band.reference.value":"3000", "band.reference.unit":"MHz"
    });
    let response = project.create_desktop_target(project.head(), Uuid::new_v4(), None, &values, "초기 목표").unwrap();
    let target = serde_json::from_value(response["target_id"].clone()).unwrap();
    project.save(project.head()).unwrap();
    (root, project, target)
}

/// @brief 잘못된 입력을 거부한 뒤 같은 요청 키로 단위만 바꿔도 SI 값, 상태와 출처는 같아야 한다.
#[test]
fn explicit_number_revalidated_before_unit_only_retry()
{
    let (root, mut project, target) = saved_band();
    let saved = project.head();
    let state = root.path().join("대역 단위").join("state.json");
    let before = fs::read(&state).unwrap();
    let count = project.revision_ids().count();
    let report = project.desktop_saved_target(Some(target)).unwrap();
    let number = field(&report, "band.reference.value");
    let command = Uuid::new_v4();
    let outside = json!({"band.reference.unit":"GHz", "band.reference.value":number});
    let error = project.apply_desktop_target_edit(saved, target, command, &outside, "범위 밖").unwrap_err();
    assert!(error.to_string().contains("기준 주파수"), "{error}");
    assert_eq!(project.head(), saved);
    assert_eq!(project.revision_ids().count(), count);
    assert_eq!(fs::read(&state).unwrap(), before);

    let unit = json!({"band.reference.unit":"GHz"});
    let apply = |project: &mut Project|
    {
        project.apply_desktop_target_edit(saved, target, command, &unit, "단위만 변경").unwrap()
    };
    let response = apply(&mut project);
    let changed = project.head();
    assert_ne!(changed, saved);
    project.save(changed).unwrap();
    drop(project);
    let mut reopened = Project::open(&root.path().join("대역 단위")).unwrap();
    assert_eq!(apply(&mut reopened), response);
    assert_eq!(reopened.revision_ids().count(), count + 1);
    assert_eq!(reopened.saved_revision(), changed);
    let mut expected = quantity(&reopened, saved, target, "reference");
    expected["display_unit"] = json!("GHz");
    assert_eq!(quantity(&reopened, changed, target, "reference"), expected);
}

/// @brief 시작점 2 GHz를 2 MHz로 다시 입력하면 실제 물리량과 출처 기록도 한 번만 바뀐다.
#[test]
fn same_digits_in_a_new_unit_change_the_physical_quantity()
{
    let (_root, mut project, target) = saved_band();
    let saved = project.head();
    let report = project.desktop_saved_target(Some(target)).unwrap();
    let number = field(&report, "band.start.value");
    let request = json!({"band.start.unit":"MHz", "band.start.value":number});
    project.apply_desktop_target_edit(saved, target, Uuid::new_v4(), &request, "시작점 재입력").unwrap();
    let before = quantity(&project, saved, target, "start");
    let after = quantity(&project, project.head(), target, "start");
    assert_eq!(before["value_si"].as_f64(), Some(2e9));
    assert_eq!(after["value_si"].as_f64(), Some(2e6));
    assert_eq!(after["display_unit"], "MHz");
    assert_eq!(after["status"], "user_entered");
    let old = before["source_refs"].as_array().unwrap();
    let new = after["source_refs"].as_array().unwrap();
    assert_eq!(new.len(), old.len() + 1);
    assert!(new.starts_with(old));
    assert!(new.last().unwrap().as_str().unwrap().contains("시작점 재입력"));
    assert_eq!(project.saved_revision(), saved);
}

/// @brief 저장한 목표 ID와 일치하는 항목의 단위·상태·출처까지 비교한다.
fn quantity(project: &Project, revision: Uuid, target: Uuid, key: &str) -> Value
{
    let document = project.read_revision(revision).unwrap();
    let selected = document["targets"].as_array().unwrap().iter()
        .find(|row| row["id"] == json!(target)).unwrap();
    selected["band"][key].clone()
}
