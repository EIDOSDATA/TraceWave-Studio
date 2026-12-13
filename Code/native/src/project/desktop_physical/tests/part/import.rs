//! @brief 새 STEP 물체를 등록하기 전의 취소·불일치와 등록 후의 보존·재전송을 검증한다.

use super::*;
use crate::cadrun::selected_step;
use crate::canonical::sha256;
use crate::jobs::{CadPurpose, JobRequest, Operation};
use std::fs;
use std::path::PathBuf;

/// @brief 이름·파일 상한·외부 참조 검사는 OCCT를 실행하거나 개정을 쓰기 전에 끝난다.
#[test]
fn part_step_import_rejects_invalid_sources_before_worker()
{
    let folder = tempfile::tempdir().unwrap();
    let project = Project::create(&folder.path().join("검토 전"), &initial()).unwrap();
    let revision = project.head();
    let worker = folder.path().join("미실행");
    let file = folder.path().join("부품.STP");
    let wrong = folder.path().join("부품.zip");
    fs::write(&wrong, PART_STEP_BYTES).unwrap();
    assert!(matches!(project.prepare_desktop_step_import(revision, &wrong, &worker), Err(Error::Schema(_))));
    assert!(matches!(project.prepare_desktop_step_import(revision, &file, &worker), Err(Error::MissingArtifact(_))));
    fs::write(&file, b"ISO-10303-21;HEADER;ENDSEC;DATA;#1=EXTERNAL_SOURCE('x');ENDSEC;END-ISO-10303-21;").unwrap();
    assert!(matches!(project.prepare_desktop_step_import(revision, &file, &worker), Err(Error::Unsupported(_))));
    let mut limit = PART_STEP_BYTES.to_vec();
    limit.resize(48 * 1024, b' ');
    fs::write(&file, &limit).unwrap();
    let (source, bytes) = selected_step(&file).unwrap();
    assert_eq!(source["chunks"].as_array().unwrap().len(), 16);
    assert_eq!(bytes, limit);
    assert_eq!(source["sha256"], sha256(&limit));
    limit.push(b' ');
    fs::write(&file, &limit).unwrap();
    assert!(matches!(project.prepare_desktop_step_import(revision, &file, &worker), Err(Error::Resource(_))));
    assert_eq!(project.head(), revision);
    assert_eq!(project.saved_revision(), revision);
    assert!(project.state.receipts.is_empty());
    assert!(project.state.epoch.is_none());
}

/// @brief 프로젝트 작업 큐에 STEP이 대기 중이면 새 검토를 접수하지 않는다.
fn queue_cad(project: &mut Project)
{
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let request = JobRequest
    {
        epoch: project.issue_epoch(now).unwrap().id,
        key: "part-step-import-busy".to_owned(),
        digest: sha256(b"part-step-import-busy"),
        expected: None,
        operation: Operation::Cad
        {
            snapshot: json!({"revision_id": project.saved_revision()}),
            worker_sha256: "1".repeat(64),
            purpose: CadPurpose::Step,
        },
    };
    project.admit_job(request, now).unwrap();
}

/// @brief 잘못된 개정과 CAD 점유는 작업자를 시작하기 전에 차단하고 검토 작업은 실행 없이 버릴 수 있다.
#[test]
fn part_step_import_checks_revision_and_worker_queue()
{
    let folder = tempfile::tempdir().unwrap();
    let mut project = Project::create(&folder.path().join("검토 대기"), &initial()).unwrap();
    let revision = project.head();
    let worker = folder.path().join("미실행");
    let file = folder.path().join("검토 취소.step");
    fs::write(&file, PART_STEP_BYTES).unwrap();
    assert!(matches!(project.prepare_desktop_step_import(Uuid::new_v4(), &file, &worker), Err(Error::Conflict(_))));
    drop(project.prepare_desktop_step_import(revision, &file, &worker).unwrap());
    assert!(project.state.epoch.is_none());
    queue_cad(&mut project);
    assert!(matches!(project.prepare_desktop_step_import(revision, &file, &worker), Err(Error::Resource(_))));
    assert_eq!(project.head(), revision);
    assert_eq!(project.saved_revision(), revision);
    assert_eq!(project.history_status().undo_count, 0);
    assert!(project.state.receipts.is_empty());
}

/// @brief OCCT의 검토 후 취소, 다른 사본·파일·작업자·개정 거절과 기존 원본의 보존을 대조한다.
#[test]
#[ignore = "TRACEWAVE_CAD_WORKER와 TRACEWAVE_STEP_PAIR의 실제 OCCT 및 mm·inch STEP 원본이 필요합니다."]
fn part_step_import_native_register_reopen_and_replay()
{
    let worker = PathBuf::from(std::env::var_os("TRACEWAVE_CAD_WORKER").unwrap());
    let pair = PathBuf::from(std::env::var_os("TRACEWAVE_STEP_PAIR").unwrap());
    let millimeters = fs::read(pair.join("millimeter 이전 위치.step")).unwrap();
    let inches = fs::read(pair.join("inch 이전 위치.step")).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("설계");
    let file = folder.path().join("새 물체.STP");
    fs::write(&file, &inches).unwrap();
    let source = part_step_source(Uuid::from_u128(2110));
    let scenario = Uuid::from_u128(2100);
    let key = physical_setup::KEY;
    let mut project = Project::create(&path, &source).unwrap();
    let original = project.head();
    let cancelled = project.prepare_desktop_step_import(original, &file, &worker).unwrap()().unwrap();
    drop(cancelled);
    assert!(project.state.epoch.is_none());
    let inspect = project.prepare_desktop_step_import(original, &file, &worker).unwrap();
    let late = project.prepare_desktop_step_import(original, &file, &worker).unwrap();
    let review = std::thread::spawn(inspect).join().unwrap().unwrap();
    let report = review.report();
    assert_eq!(report["name"], "새 물체.STP");
    assert_eq!(report["source_length_unit"], "inch");
    assert_eq!(report["source_to_mm"], 25.4);
    assert_eq!(report["solid_count"], 1);
    assert_eq!(report["sha256"], sha256(&inches));
    assert_eq!(report["project_id"], json!(project.id()));
    assert_eq!(report["revision_id"], json!(original));
    let register = |project: &mut Project|
    {
        project.apply_desktop_step_import(&review, &worker, scenario, "새 조립체", "설치 검토")
    };
    let mut copy = Project::create(&folder.path().join("같은 ID 사본"), &source).unwrap();
    assert!(matches!(register(&mut copy), Err(Error::Conflict(_))));
    let busy_review = copy.prepare_desktop_step_import(original, &file, &worker).unwrap()().unwrap();
    queue_cad(&mut copy);
    assert!(matches!(copy.apply_desktop_step_import(&busy_review, &worker, scenario, "새 조립체", "설치 검토"),
        Err(Error::Resource(_))));
    assert_eq!(copy.head(), original);
    assert!(copy.state.receipts.is_empty());
    let other = folder.path().join("다른 작업자");
    assert!(matches!(project.apply_desktop_step_import(&review, &other, scenario, "새 조립체", "설치 검토"),
        Err(Error::Integrity(_))));
    fs::write(&file, &millimeters).unwrap();
    assert!(matches!(register(&mut project), Err(Error::Integrity(_))));
    fs::write(&file, &inches).unwrap();
    assert!(project.apply_desktop_step_import(&review, &worker, Uuid::new_v4(), "새 조립체", "설치 검토").is_err());
    assert_eq!(project.head(), original);
    assert_eq!(project.saved_revision(), original);
    assert!(project.state.receipts.is_empty());
    let receipt = register(&mut project).unwrap();
    let applied = receipt.new_revision;
    assert_eq!(receipt.changed_ids.len(), 1);
    let id = receipt.changed_ids[0];
    let stale = late().unwrap();
    assert!(matches!(project.apply_desktop_step_import(&stale, &worker, scenario, "늦은 검토", "다른 요청"),
        Err(Error::Conflict(_))));
    assert_eq!(project.head(), applied);
    assert_eq!(project.saved_revision(), original);
    let document = project.read_revision(applied).unwrap();
    let parts = document["extensions"][key]["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0], source["extensions"][key]["parts"][0]);
    assert_eq!(parts[1]["id"], json!(id));
    assert_eq!(parts[1]["scenario_id"], json!(scenario));
    assert_eq!(parts[1]["name"], "새 조립체");
    assert_eq!(parts[1]["source_refs"], json!(["사용자 변경 사유: 설치 검토"]));
    assert_eq!(parts[1]["visible"], true);
    assert_eq!(parts[1]["include_in_export"], false);
    assert_eq!(parts[1]["include_in_em"], false);
    for key in ["x", "y", "z", "yaw"]
    {
        assert_eq!(parts[1][key]["value_si"], 0.0);
    }
    assert_eq!(document["extensions"]["rfad.network-library"], source["extensions"]["rfad.network-library"]);
    assert_eq!(project.read_revision(original).unwrap(), source);
    project.save(applied).unwrap();
    drop(project);

    fs::remove_file(&file).unwrap();
    let mut reopened = Project::open(&path).unwrap();
    assert_eq!(register(&mut reopened).unwrap(), receipt);
    assert!(matches!(reopened.apply_desktop_step_import(&review, &worker, scenario, "다른 이름", "설치 검토"),
        Err(Error::Conflict(_))));
    assert_eq!(reopened.head(), applied);
    assert_eq!(reopened.saved_revision(), applied);
    assert_eq!(reopened.history_status().undo_count, 1);
    assert_eq!(reopened.saved_part_step(applied, id).unwrap().1, inches);
    let check = reopened.inspect_desktop_part_step(applied, id, &worker).unwrap();
    assert_eq!(check["sha256"], report["sha256"]);
    assert_eq!(check["volume_mm3"], report["volume_mm3"]);
    let undo = reopened.undo(&history_request(applied)).unwrap();
    assert_eq!(reopened.read_revision(undo.new_revision).unwrap()["extensions"], source["extensions"]);
    let redo = reopened.redo(&history_request(undo.new_revision)).unwrap();
    assert_eq!(reopened.read_revision(redo.new_revision).unwrap()["extensions"], document["extensions"]);
    println!("원본 {} · 작업자 {} · 고체 {}개 · {} mm³ · 기존 1개 + 등록 1개",
        report["sha256"], report["worker_sha256"], report["solid_count"], report["volume_mm3"]);
}
