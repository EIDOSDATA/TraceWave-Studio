//! @brief 검사 당시 기대 관계, 범위와 현재 도체 이동 가능 여부를 독립 프로젝트에서 확인한다.

use super::{Selection, current, historical_caption, recorded, row_for, status};
use crate::workspace::target_band::history::CheckHistory;
use serde_json::{Value, json};
use std::{fs, path::PathBuf};
use tracewave_core::Project;
use uuid::Uuid;

const RULE: Uuid = Uuid::from_u128(2400);

/// @brief 시험에서 새로 생성한 사본만 회수한다.
struct Folder(PathBuf);

impl Drop for Folder
{
    fn drop(&mut self)
    {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// @brief 겹친 도체 중 하나를 EM 범위에서만 제외한다.
fn sample() -> (Folder, Project)
{
    let path = std::env::temp_dir().join(format!("tracewave-connection-{}", Uuid::new_v4()));
    fs::create_dir(&path).unwrap();
    let folder = Folder(path);
    let mut source: Value = serde_json::from_slice(include_bytes!("../../../../../../tests/fixtures/initial.json")).unwrap();
    let mut other = source["geometry"][0].clone();
    other["id"] = json!(Uuid::from_u128(2401));
    other["name"] = json!("도체 B");
    other["include_in_em"] = json!(false);
    source["connections"] = json!([{
        "id":RULE, "name":"분리 검토", "kind":"isolated",
        "object_ids":[source["geometry"][0]["id"], other["id"]], "source_refs":["회로도"]
    }]);
    source["geometry"].as_array_mut().unwrap().push(other);
    let project = Project::create(&folder.0.join("project"), &source).unwrap();
    (folder, project)
}

/// @brief 같은 장치의 기대 변경과 삭제 뒤에도 검사 원문과 당시의 실제 접촉을 보존한다.
#[test]
fn connection_history_keeps_original_intent_and_hides_stale_locations()
{
    let (folder, mut project) = sample();
    let first = project.saved_revision();
    let before = project.desktop_check_saved_connections(first, "all").unwrap();
    let em = project.desktop_check_saved_connections(first, "em").unwrap();
    project.desktop_check_saved_design_rules(first, None, "all").unwrap();
    let prior = historical_caption(&before, recorded(&before)[0]);
    assert!(prior.contains("의도적 분리 · 같은 연결 성분 · 위반"));
    assert!(prior.contains("대상 B 도체 B"));
    assert!(historical_caption(&em, recorded(&em)[0]).contains("연결 미정 · 미평가"));
    assert_eq!(CheckHistory::connections(&project, "all").position(), (0, 1));
    assert_eq!(CheckHistory::connections(&project, "export").position(), (0, 0));

    let change = project.apply_desktop_connection(first, Some(RULE), Uuid::new_v4(),
        &json!({"kind":"connected"}), "연결 필요").unwrap();
    assert!(current(Some(&before), &json!(first), false).is_none());
    project.save(change.new_revision).unwrap();
    let saved = project.saved_revision();
    let current_rules = project.desktop_saved_connections(saved).unwrap();
    let rule = &current_rules["records"][0];
    assert!(row_for(&before, rule).is_none());
    let after = project.desktop_check_saved_connections(saved, "all").unwrap();
    assert_eq!(status(row_for(&after, rule).unwrap()), "만족");
    let path = folder.0.join("project");
    let state = fs::read(path.join("state.json")).unwrap();
    let index = fs::read(path.join("rule-reports/index.json")).unwrap();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    let mut history = CheckHistory::connections(&project, "all");
    assert_eq!(history.position(), (1, 2));
    assert_eq!(current(history.report.as_ref(), &json!(saved), true), Some(&after));
    history.select(&project, 0);
    assert_eq!(history.report.as_ref(), Some(&before));
    assert!(current(history.report.as_ref(), &json!(saved), true).is_none());
    history.select(&project, 1);
    assert_eq!(history.report.as_ref(), Some(&after));
    assert_eq!(CheckHistory::connections(&project, "em").report.as_ref(), Some(&em));
    assert_eq!(project.desktop_check_saved_connections(saved, "all").unwrap(), after);
    assert_eq!(fs::read(path.join("state.json")).unwrap(), state);
    assert_eq!(fs::read(path.join("rule-reports/index.json")).unwrap(), index);

    let removed = project.remove_desktop_connection(saved, RULE, Uuid::new_v4(), "도체 검토 종료").unwrap();
    project.save(removed.new_revision).unwrap();
    let empty = project.desktop_saved_connections(removed.new_revision).unwrap();
    assert_eq!(empty["records"], json!([]));
    let archive = CheckHistory::connections(&project, "all");
    assert_eq!(archive.report.as_ref(), Some(&after));
    assert!(current(archive.report.as_ref(), &empty["revision_id"], true).is_none());
}

/// @brief 같은 개정과 규칙이라도 범위가 다르면 기존 도체 이동 요청을 재사용할 수 없다.
#[test]
fn connection_selection_tracks_scope_revision_and_terminals()
{
    let (_folder, project) = sample();
    let revision = project.saved_revision();
    let saved = project.desktop_saved_connections(revision).unwrap();
    let mut rule = saved["records"][0].clone();
    let mut all = project.desktop_check_saved_connections(revision, "all").unwrap();
    let em = project.desktop_check_saved_connections(revision, "em").unwrap();
    let selected = Selection::read(&all, &rule).unwrap();
    assert_ne!(selected, Selection::read(&em, &rule).unwrap());
    all["revision_id"] = json!(Uuid::new_v4());
    assert_ne!(selected, Selection::read(&all, &rule).unwrap());
    rule["endpoints"][1]["id"] = json!(Uuid::new_v4());
    assert!(Selection::read(&all, &rule).is_none());
}

/// @brief 문제 목록의 행이 검사 표에도 있을 때 한 번만 표시하고 생략된 문제는 복원한다.
#[test]
fn connection_history_distinguishes_unrecorded_rows_from_unknown_contact()
{
    let (_folder, project) = sample();
    let revision = project.saved_revision();
    let mut report = project.desktop_check_saved_connections(revision, "em").unwrap();
    let saved = project.desktop_saved_connections(revision).unwrap();
    let rule = &saved["records"][0];
    assert_eq!(recorded(&report).len(), 1);
    report["checks"] = json!([]);
    assert_eq!(recorded(&report).len(), 1);
    assert_eq!(status(row_for(&report, rule).unwrap()), "미평가");
    report["issues"] = json!([]);
    assert!(row_for(&report, rule).is_none());
    assert!(recorded(&report).is_empty());
}
