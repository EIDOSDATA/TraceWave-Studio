//! @brief 비동기 계산 중 설계가 바뀌면 이전 준비 계획을 게시하지 않는다.

use super::*;
use std::fs;

/// @brief 계획 해석 및 작업 게시 전에 기준 개정부터 검사하는지 확인한다.
fn pending(project: &Project) -> DesktopSolverPlan
{
    let preparation = Preparation
    {
        project: project.id(),
        root: project.root.clone(),
        revision: project.saved_revision(),
        condition: Uuid::new_v4(),
        name: "기존 입력".to_owned(),
        command: Uuid::new_v4(),
        snapshot_job: Uuid::new_v4(),
        snapshot: Value::Null,
        executable: PathBuf::new(),
        profile: "rfad.openems.pcb-single-port/0.1",
    };
    DesktopSolverPlan
    {
        preparation,
        plan: Value::Null,
    }
}

/// @brief 저장 전후 어느 시점에 계산이 끝나도 과거 입력으로 준비 작업이 추가되지 않는다.
#[test]
fn changed_revision_rejects_a_pending_plan_before_publication()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("계산 중 편집");
    let source = serde_json::from_slice(include_bytes!("../../../tests/fixtures/initial.json")).unwrap();
    let mut project = Project::create(&path, &source).unwrap();
    let first = project.head();
    let editing = pending(&project);
    let saved = pending(&project);
    let edit = project.apply_desktop_object_name(first, Uuid::new_v4(), "board", Uuid::from_u128(1), "변경한 기판").unwrap();
    for (plan, save) in [(editing, false), (saved, true)]
    {
        if save
        {
            project.save(edit.new_revision).unwrap();
        }
        let before = fs::read(path.join("state.json")).unwrap();
        assert!(matches!(project.publish_desktop_solver_preparation(plan), Err(Error::Conflict(_))));
        assert_eq!(fs::read(path.join("state.json")).unwrap(), before);
        assert!(project.desktop_job_preview(1).is_empty());
        assert_eq!(project.head(), edit.new_revision);
        assert_eq!(project.read_revision(first).unwrap(), source);
    }
}
