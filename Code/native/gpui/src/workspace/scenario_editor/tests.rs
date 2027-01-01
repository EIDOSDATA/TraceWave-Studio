//! @brief 같은 이름의 설치 후보 선택과 활성화가 저장한 입력 및 과거 결과에 미치는 영향을 확인한다.

use super::{model::Baseline, summary::counts};
use serde_json::{Value, json};
use std::path::PathBuf;
use tracewave_core::Project;
use uuid::Uuid;

const FIRST: Uuid = Uuid::from_u128(191);
const SECOND: Uuid = Uuid::from_u128(192);
const REASON: &str = "기판 단독과 설치 조건 대조";

/// @brief 시험마다 만든 독립 프로젝트만 정리한다.
struct Folder(PathBuf);

impl Drop for Folder
{
    fn drop(&mut self)
    {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// @brief 과거 S11과 표시 이름이 같은 두 시나리오의 원본 출처를 보존한다.
fn example() -> (Folder, Project)
{
    let mut document: Value = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json")).unwrap();
    document["extensions"]["rfad.physical_setup"] = json!({
        "schema": "rfad.physical-setup/0.1",
        "stack": null,
        "scenarios": [
            {"id": FIRST, "name": "설치 시험", "source_refs": ["도면 A"]},
            {"id": SECOND, "name": "설치 시험", "source_refs": ["도면 B"]},
        ],
        "active_scenario_id": FIRST,
        "surfaces": [],
        "parts": [],
    });
    let root = std::env::temp_dir().join(format!("tracewave-scenario-{}", Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    let folder = Folder(root);
    let project = Project::create(&folder.0.join("project"), &document).unwrap();
    (folder, project)
}

/// @brief 목록의 동일한 두 이름은 전체 ID로 구별하고 기준 기판에는 임의의 ID를 붙이지 않는다.
#[test]
fn matching_scenario_names_remain_distinct_in_the_list()
{
    let (_folder, project) = example();
    let baseline = Baseline::read(&project).unwrap();
    let title = |id, state: &str| baseline.choices.iter().find(|choice| choice.id == id).unwrap().list_caption(state);
    assert_eq!(title(Some(FIRST), "저장됨"), format!("설치 시험 · 저장됨\n{FIRST}"));
    assert_eq!(title(Some(SECOND), "후보 · 선택됨"), format!("설치 시험 · 후보 · 선택됨\n{SECOND}"));
    assert_eq!(title(None, "활성"), format!("{} · 활성", baseline.describe(None)));
}

/// @brief 미리 본 후보의 ID·출처와 저장한 활성 상태가 섞이지 않는다.
#[test]
fn selection_and_review_do_not_activate_the_candidate()
{
    let (_folder, mut project) = example();
    let baseline = Baseline::read(&project).unwrap();
    assert_eq!(baseline.active, Some(FIRST));
    assert_ne!(baseline.describe(Some(FIRST)), baseline.describe(Some(SECOND)));
    let chosen = baseline.select(&project, Some(SECOND)).unwrap();
    let again = baseline.select(&project, Some(SECOND)).unwrap();
    assert_eq!(again.id, chosen.id);
    assert_ne!(again.request, chosen.request);
    assert_eq!(chosen.report["source_refs"], json!(["도면 B"]));
    assert_eq!(chosen.report["active_scenario_id"], json!(FIRST));
    assert_eq!(chosen.conditions.as_ref().unwrap()["missing"].as_array().unwrap().len(), 6);
    let active = baseline.select(&project, Some(FIRST)).unwrap();
    assert!(baseline.review(&project, &active, REASON).is_err());
    assert!(baseline.review(&project, &chosen, " ").is_err());
    assert!(baseline.select(&project, Some(Uuid::new_v4())).is_err());
    let review = baseline.review(&project, &chosen, REASON).unwrap();
    assert!(review.apply(&mut project, None, REASON).is_err());
    assert!(review.apply(&mut project, chosen.id, "사유 변경").is_err());
    assert_eq!(project.head(), baseline.revision);
    assert_eq!(project.history_status().undo_count, 0);
}

/// @brief 선택·검토·닫기 확인의 접근성 요청을 구분하고, 같은 검토를 다시 적용해도 원래 영수증만 받는다.
#[test]
fn returning_to_review_expires_controls_without_reissuing_the_command()
{
    let (_folder, mut project) = example();
    let baseline = Baseline::read(&project).unwrap();
    let mut chosen = baseline.select(&project, Some(SECOND)).unwrap();
    let initial = chosen.request;
    assert!(chosen.selection_status().contains("6개가 미정"));
    let review = baseline.review(&project, &chosen, REASON).unwrap();
    chosen.expire_controls();
    let preview = chosen.request;
    assert_ne!(initial, preview);
    chosen.expire_controls();
    let confirmation = chosen.request;
    chosen.expire_controls();
    assert_ne!(chosen.request, preview);
    assert_ne!(chosen.request, confirmation);
    assert_eq!(chosen.id, Some(SECOND));
    assert_eq!(project.head(), baseline.revision);
    let revision = review.apply(&mut project, chosen.id, REASON).unwrap();
    assert_eq!(review.apply(&mut project, chosen.id, REASON).unwrap(), revision);
    assert_eq!(project.history_status().undo_count, 1);
}

/// @brief 기준 PCB 전환은 저장한 해석 입력과 과거 자료 출처를 다시 쓰지 않는다.
#[test]
fn activation_persists_only_once_and_preserves_solver_and_network_sources()
{
    let (folder, mut project) = example();
    let settings = json!({
        "frequency_hz": {"start": 2.3e9, "stop": 2.5e9, "count": 31},
        "grid_mm": 1.0, "air_padding_mm": 20.0, "curve_tolerance_mm": 0.05,
        "max_timesteps": 12000, "end_criterion": 1e-5,
    });
    let setup = project.create_desktop_solver_condition(project.head(), Uuid::new_v4(), "설치 전 기록", &settings).unwrap();
    project.save(setup.new_revision).unwrap();
    let original = Baseline::read(&project).unwrap();
    let before = project.read_revision(original.revision).unwrap();
    let history = project.history_status().undo_count;
    let pcb = original.select(&project, None).unwrap();
    assert!(pcb.conditions.is_none());
    let review = original.review(&project, &pcb, REASON).unwrap();
    let revision = review.apply(&mut project, None, REASON).unwrap();
    assert_eq!(project.saved_revision(), original.revision);
    assert_ne!(revision, original.revision);
    assert!(original.select(&project, Some(SECOND)).is_err());
    project.save(revision).unwrap();
    drop(project);

    let mut reopened = Project::open(&folder.0.join("project")).unwrap();
    assert_eq!(review.apply(&mut reopened, None, REASON).unwrap(), revision);
    assert_eq!(reopened.history_status().undo_count, history + 1);
    let current = Baseline::read(&reopened).unwrap();
    assert_eq!(current.active, None);
    let first = original.history.as_ref().unwrap();
    let second = current.history.as_ref().unwrap();
    assert_ne!(first["design"]["installation_sha256"], second["design"]["installation_sha256"]);
    assert_eq!(first["saved"], second["saved"]);
    assert_eq!(reopened.read_revision(original.revision).unwrap(), before);
    let mut expected = before["extensions"].clone();
    expected["rfad.physical_setup"]["active_scenario_id"] = Value::Null;
    assert_eq!(reopened.read_revision(revision).unwrap()["extensions"], expected);
}

/// @brief 표시와 STEP 포함, 해석 요청 수를 각각 집계한다.
#[test]
fn counts_independent_destinations()
{
    let report = json!({"parts": [
        {"visible": true, "include_in_export": false, "include_in_em": false},
        {"visible": true, "include_in_export": true, "include_in_em": false},
    ]});
    assert_eq!(counts(&report), "외부 물체 2개 · 표시 2 · STEP 1 · 해석 요청 0");
}
