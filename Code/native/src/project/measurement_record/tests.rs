//! @brief 측정 기록에 아직 연결하지 않은 첨부도 등록한 식별자와 크기로만 조회한다.

mod recorded;

use super::ATTACHMENT_LIMIT;
use crate::{Error, Project, SelectedMeasurementAttachment};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use uuid::Uuid;

const NOW: i64 = 1_796_641_200;

/// @brief 기록 편집을 중단해 원문만 등록된 프로젝트를 저장 후 다시 연다.
fn registered_attachment(root: &Path) -> (Project, Uuid)
{
    let path = root.join("교정 원본");
    let initial = serde_json::from_slice(include_bytes!("../../../tests/fixtures/initial.json")).unwrap();
    let mut project = Project::create(&path, &initial).unwrap();
    let file = root.join("교정 확인서.txt");
    fs::write(&file, "시험용 교정 성적서").unwrap();
    let selected = SelectedMeasurementAttachment::open(file).unwrap();
    let descriptor = project.register_measurement_attachment_file(
        &selected, "calibration", project.head(), Uuid::new_v4(),
    ).unwrap();
    let id = serde_json::from_value(descriptor["id"].clone()).unwrap();
    drop(project);
    (Project::open(&path).unwrap(), id)
}

/// @brief 조회 키와 실제 보존 경로가 같아도 설명의 ID가 다르면 해당 첨부의 바이트를 반환하지 않는다.
#[test]
fn attachment_id_must_match_the_registry_key()
{
    let root = tempfile::tempdir().unwrap();
    let (mut project, id) = registered_attachment(root.path());
    let state = project.root.join("state.json");
    let before = fs::read(&state).unwrap();
    let page = json!({"offset":0,"limit":16});
    let original = project.read_measurement_attachment(id, &page).unwrap();
    assert_eq!(original["id"], json!(id));
    let context = project.read_measurement_context(None, &page, NOW).unwrap();
    assert_eq!(context["total"], 0);
    assert_eq!(context["attachments"][0]["id"], json!(id));

    project.state.measurement_attachments.get_mut(&id).unwrap()["id"] = json!(Uuid::new_v4());
    assert!(matches!(project.read_measurement_attachment(id, &page), Err(Error::Integrity(_))));
    assert!(matches!(project.read_measurement_context(None, &page, NOW), Err(Error::Integrity(_))));
    assert_eq!(fs::read(&state).unwrap(), before);
    let path = project.root.clone();
    drop(project);
    let reopened = Project::open(&path).unwrap();
    assert_eq!(reopened.read_measurement_attachment(id, &page).unwrap(), original);
}

/// @brief 잘못된 크기가 목록과 다음 첨부의 합계에 반영되기 전에 원래 상한 진단으로 차단한다.
#[test]
fn invalid_length_never_reaches_attachment_accounting()
{
    let root = tempfile::tempdir().unwrap();
    let (mut project, id) = registered_attachment(root.path());
    let state = project.root.join("state.json");
    let before = fs::read(&state).unwrap();
    let input = json!({"offset":0,"limit":1});
    for size in [Value::Null, json!(-1), json!(0), json!(1.5), json!(ATTACHMENT_LIMIT + 1), json!(u64::MAX)]
    {
        project.state.measurement_attachments.get_mut(&id).unwrap()["artifact"]["bytes"] = size;
        let error = project.read_measurement_context(None, &input, NOW).unwrap_err();
        assert!(matches!(error, Error::Resource(_)));
    }
    let second = root.path().join("시료 기록.txt");
    fs::write(&second, "장착 기록").unwrap();
    let file = SelectedMeasurementAttachment::open(second).unwrap();
    let result = project.register_measurement_attachment_file(&file, "specimen", project.head(), Uuid::new_v4());
    assert!(matches!(result, Err(Error::Resource(_))));
    assert_eq!(project.state.measurement_attachments.len(), 1);
    assert_eq!(fs::read(&state).unwrap(), before);
}
