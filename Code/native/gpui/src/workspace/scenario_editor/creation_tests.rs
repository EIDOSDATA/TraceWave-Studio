//! @brief 빈 설치 환경, 기존 물체, 같은 이름의 후보와 사용자 입력을 독립 프로젝트에서 대조한다.

use super::{creation::Checked, model::Baseline};
use serde_json::{Value, json};
use std::path::PathBuf;
use tracewave_core::{HistoryRequest, LengthDisplayUnit, Project};
use uuid::Uuid;

const NAME: &str = "설치 비교 1";
const REASON: &str = "기존 설치 상태와 후보 비교";
const KEY: &str = "rfad.physical_setup";

/// @brief 시험마다 새로 만든 작업 폴더만 정리한다.
struct Folder(PathBuf);

impl Drop for Folder
{
    fn drop(&mut self)
    {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// @brief 새 설계와 저장된 기판이 같은 생성 경로를 사용하도록 시험 폴더만 준비한다.
fn folder() -> Folder
{
    let root = std::env::temp_dir().join(format!("tracewave-first-installation-{}", Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    Folder(root)
}

/// @brief 기존 네트워크 자료가 있는 프로젝트에 지정한 수의 시나리오를 넣는다.
fn setup(count: usize) -> (Folder, Project)
{
    let mut document: Value = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json")).unwrap();
    if count > 0
    {
        let candidates = (1..=count).map(|index|
        {
            json!({"name": NAME, "id": Uuid::from_u128(index as u128), "source_refs": ["원본 도면"]})
        }).collect::<Vec<_>>();
        document["extensions"][KEY] = json!({
            "schema": "rfad.physical-setup/0.1",
            "active_scenario_id": Uuid::from_u128(1),
            "stack": null,
            "surfaces": [],
            "parts": [],
            "scenarios": candidates,
        });
    }
    let folder = folder();
    let project = Project::create(&folder.0.join("설계"), &document).unwrap();
    (folder, project)
}

/// @brief 취소·입력 변경과 길이 초과는 사용자 저장본이나 영수증을 변경하지 않는다.
#[test]
fn cancelled_or_changed_input_does_not_add_a_candidate()
{
    let (_folder, mut project) = setup(0);
    let base = Baseline::read(&project).unwrap();
    assert_eq!(base.choices.len(), 1);
    assert_eq!(base.active, None);
    assert!(Checked::preview(&base, &project, "  ", REASON).is_err());
    assert!(Checked::preview(&base, &project, NAME, "  ").is_err());
    assert!(Checked::preview(&base, &project, &"가".repeat(129), REASON).is_err());
    assert!(Checked::preview(&base, &project, NAME, &"나".repeat(513)).is_err());
    let review = Checked::preview(&base, &project, NAME, REASON).unwrap();
    assert!(review.apply(&mut project, "새 이름", REASON).is_err());
    assert!(review.apply(&mut project, NAME, "새 사유").is_err());
    drop(review);
    assert_eq!(project.saved_revision(), base.revision);
    assert_eq!(project.head(), base.revision);
    assert_eq!(project.history_status().undo_count, 0);
    assert!(project.read_revision(project.head()).unwrap()["extensions"].get(KEY).is_none());
}

/// @brief 첫 후보는 활성화하거나 온습도를 임의로 채우지 않는다. 재개 후 재전송해도 한 건이다.
#[test]
fn first_candidate_remains_inactive_with_six_missing_conditions_and_one_receipt()
{
    let (folder, mut project) = setup(0);
    let base = Baseline::read(&project).unwrap();
    let before = project.read_revision(base.revision).unwrap();
    let review = Checked::preview(&base, &project, NAME, REASON).unwrap();
    let stale = Checked::preview(&base, &project, "다음 후보", REASON).unwrap();
    let receipt = review.apply(&mut project, NAME, REASON).unwrap();
    let id = review.registered(&project, &receipt, base.active).unwrap();
    assert_eq!(receipt.changed_ids, vec![id]);
    assert_ne!(receipt.new_revision, base.revision);
    assert_eq!(project.head(), receipt.new_revision);
    assert_eq!(project.saved_revision(), base.revision);
    assert!(stale.apply(&mut project, "다음 후보", REASON).is_err());
    project.save(receipt.new_revision).unwrap();
    drop(project);

    let mut reopened = Project::open(&folder.0.join("설계")).unwrap();
    let replay = review.apply(&mut reopened, NAME, REASON).unwrap();
    assert_eq!(replay.changed_ids, receipt.changed_ids);
    assert_eq!(replay.new_revision, receipt.new_revision);
    assert_eq!(reopened.history_status().undo_count, 1);
    let after = Baseline::read(&reopened).unwrap();
    assert_eq!(after.active, None);
    assert_eq!(after.choices.len(), 2);
    let selected = after.select(&reopened, Some(id)).unwrap();
    assert_eq!(selected.report["source_refs"], json!([review.source]));
    assert_eq!(selected.report["parts"], json!([]));
    assert_eq!(selected.conditions.unwrap()["missing"].as_array().unwrap().len(), 6);
    assert_eq!(reopened.read_revision(base.revision).unwrap(), before);
    let mut extensions = reopened.read_revision(after.revision).unwrap()["extensions"].clone();
    extensions.as_object_mut().unwrap().remove(KEY);
    assert_eq!(extensions, before["extensions"]);
}

/// @brief 기존 활성 물체와 원본 출처를 그대로 두고 중복 이름도 다른 ID로 구분한다.
#[test]
fn existing_part_and_active_id_survive_same_name_creation()
{
    let (_folder, mut project) = setup(1);
    let first = Uuid::from_u128(1);
    let input = json!({
        "section": "part", "record_id": null, "operation": "set",
        "changes": {"name": "기준 상자", "scenario_id": first, "x": "1.25", "include_in_em": false},
        "reason": "원본 배치",
    });
    let part = project.apply_desktop_physical_setup(project.head(), Uuid::new_v4(), &input).unwrap();
    project.save(part.new_revision).unwrap();
    let base = Baseline::read(&project).unwrap();
    let before = project.read_revision(base.revision).unwrap();
    let review = Checked::preview(&base, &project, NAME, REASON).unwrap();
    let receipt = review.apply(&mut project, NAME, REASON).unwrap();
    let id = review.registered(&project, &receipt, base.active).unwrap();
    assert!(review.registered(&project, &receipt, None).is_err());
    assert_ne!(id, first);
    project.save(receipt.new_revision).unwrap();
    let current = Baseline::read(&project).unwrap();
    assert_eq!(current.active, Some(first));
    assert_ne!(current.describe(Some(first)), current.describe(Some(id)));
    assert_eq!(current.select(&project, Some(id)).unwrap().report["parts"], json!([]));
    let after = project.read_revision(receipt.new_revision).unwrap();
    let mut setup = after["extensions"][KEY].clone();
    let rows = setup["scenarios"].as_array_mut().unwrap();
    assert_eq!(rows.len(), 2);
    rows.retain(|row| row["id"] != json!(id));
    assert_eq!(setup, before["extensions"][KEY]);
}

/// @brief 상한에서 기존 후보를 잘라내거나 덮어쓰지 않는다.
#[test]
fn full_list_rejects_addition_without_eviction()
{
    let (_folder, project) = setup(16);
    let base = Baseline::read(&project).unwrap();
    assert_eq!(base.choices.len(), 17);
    assert!(Checked::preview(&base, &project, NAME, REASON).is_err());
    assert_eq!(project.head(), base.revision);
    assert_eq!(project.history_status().undo_count, 0);
}

/// @brief 새 설계에서 원본 이름·사유를 저장하고 실행 취소와 다시 실행 뒤 같은 등록 ID를 확인한다.
#[test]
fn first_candidate_round_trips_in_a_blank_design()
{
    let folder = folder();
    let path = Project::create_desktop_blank(&folder.0, "설계", "외부 환경 검토", LengthDisplayUnit::Micrometer).unwrap();
    let mut project = Project::open(&path).unwrap();
    let base = Baseline::read(&project).unwrap();
    let before = project.read_revision(base.revision).unwrap();
    let name = "설치  A/B";
    let reason = "  원문 대조  · 한글 시험  ";
    let checked = Checked::preview(&base, &project, name, reason).unwrap();
    let receipt = checked.apply(&mut project, name, reason).unwrap();
    let id = checked.registered(&project, &receipt, base.active).unwrap();
    project.save(receipt.new_revision).unwrap();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    let request = |expected_revision| HistoryRequest
    {
        request_key: Uuid::new_v4(),
        command_id: Uuid::new_v4(),
        expected_revision,
    };
    let saved = project.read_revision(receipt.new_revision).unwrap();
    let row = &saved["extensions"][KEY]["scenarios"][0];
    assert_eq!(row["id"], json!(id));
    assert_eq!(row["name"], name);
    assert!(row["source_refs"][0].as_str().unwrap().ends_with(reason));
    assert_eq!(saved["board"], before["board"]);
    assert_eq!(saved["stackup"], before["stackup"]);
    assert!(saved["extensions"][KEY]["active_scenario_id"].is_null());
    let undone = project.undo(&request(receipt.new_revision)).unwrap();
    assert_eq!(project.read_revision(undone.new_revision).unwrap()["extensions"], before["extensions"]);
    let redone = project.redo(&request(undone.new_revision)).unwrap();
    assert_eq!(project.read_revision(redone.new_revision).unwrap()["extensions"], saved["extensions"]);
    assert_eq!(project.saved_revision(), receipt.new_revision);
}

/// @brief 영수증에 변경 ID가 없거나 서로 다른 ID가 섞이면 첫 항목을 임의로 사용하지 않는다.
#[test]
fn receipt_must_identify_the_new_scenario_exactly_once()
{
    let (_folder, mut project) = setup(0);
    let base = Baseline::read(&project).unwrap();
    let checked = Checked::preview(&base, &project, NAME, REASON).unwrap();
    let mut receipt = checked.apply(&mut project, NAME, REASON).unwrap();
    receipt.changed_ids.push(Uuid::new_v4());
    assert!(checked.registered(&project, &receipt, base.active).is_err());
    receipt.changed_ids.remove(0);
    assert!(checked.registered(&project, &receipt, base.active).is_err());
    receipt.changed_ids.clear();
    assert!(checked.registered(&project, &receipt, base.active).is_err());
    assert_eq!(project.history_status().undo_count, 1);
}
