//! @brief 인계 원본·검수와 보존 ZIP이 다른 작업이나 개정과 섞이지 않음을 검사한다.

use super::evidence::toggle;
use super::exchange::{describe, name};
use super::publication::publication;
use serde_json::{Value, json};

/// @brief 동일한 이름으로 게시하고 재검수한 둘의 연결 조건을 만든다.
fn records() -> (Value, Value, Value, Value)
{
    let source = json!({"snapshot_id":"s", "revision_id":"r", "project_id":"p", "content_hash":"a".repeat(64)});
    let manifest = "b".repeat(64);
    let artifacts = json!([
        {"role":"job", "uri":"projects/한글/artifacts/원본/fabrication.gbrjob", "bytes":129, "sha256":"c".repeat(64)},
        {"role":"manifest", "sha256":manifest}
    ]);
    let origin = json!({"job_id":"original", "operation_method":"export.build", "format":"gerber_job",
        "state":"completed", "profile":"rfad.exchange.cam/0.1", "project_id":"p", "manifest_sha256":manifest,
        "result":{"snapshot":source, "status":"generated_unverified", "artifacts":artifacts}});
    let checks = json!([{"role":"verification","uri":"projects/한글/artifacts/검수/verification.json"}]);
    let task = json!({"job_id":"check", "operation_method":"export.verify", "state":"completed",
        "profile":"rfad.exchange.cam/0.1", "project_id":"p", "result":{"original_job_id":"original",
            "snapshot":source, "status":"passed_profile", "source_manifest_sha256":manifest, "artifacts":checks}});
    let row = json!({"kind":"output", "name":"export.verify", "id":"check", "listed_in_revision":"r",
        "detail":{"artifacts":checks}});
    (row, source, task, origin)
}

/// @brief 같은 CAM 원본을 여러 번 확인한 작업을 구별하고 검수 파일은 주 파일로 표시하지 않는다.
#[test]
fn identifies_each_check_and_the_primary_file_without_project_paths()
{
    let (mut row, source, mut task, origin) = records();
    assert!(describe(0, &row, &source, &task, &origin).is_ok());
    let first = name(&row);
    row["id"] = json!("second");
    task["job_id"] = json!("second");
    assert_ne!(first, name(&row));
    assert!(describe(1, &row, &source, &task, &origin).is_ok());
    let build = json!({"kind":"output", "name":"export.build", "id":"original", "listed_in_revision":"r",
        "detail":{"format":"gerber_job", "artifacts":origin["result"]["artifacts"]}});
    assert_eq!(name(&build), "GERBER_JOB 발행 · fabrication.gbrjob · original");
    assert!(describe(2, &build, &source, &origin, &origin).is_ok());
}

/// @brief 동명 파일이나 같은 개정만으로 검사 대상과 연결하지 않는다.
#[test]
fn rejects_mixed_jobs_hashes_and_sources()
{
    let (row, source, task, origin) = records();
    for field in ["profile", "project_id", "state", "job_id", "manifest_sha256"]
    {
        let mut wrong = origin.clone();
        wrong[field] = json!("다른 작업");
        assert!(describe(0, &row, &source, &task, &wrong).is_err(), "{field}");
    }
    for field in ["content_hash", "snapshot_id", "revision_id"]
    {
        let mut wrong = origin.clone();
        wrong["result"]["snapshot"][field] = json!("다른 원본");
        assert!(describe(0, &row, &source, &task, &wrong).is_err(), "{field}");
    }
    let mut wrong = task.clone();
    wrong["result"]["source_manifest_sha256"] = json!("d".repeat(64));
    assert!(describe(0, &row, &source, &wrong, &origin).is_err());
    let mut wrong = origin.clone();
    wrong["result"]["artifacts"][0]["role"] = json!("verification");
    assert!(describe(0, &row, &source, &task, &wrong).is_err());
}

/// @brief 종류가 다른 같은 식별자를 별개로 유지하고 페이지를 넘어도 64건 상한을 지킨다.
#[test]
fn copy_selection_retains_the_other_kind_and_rejects_overflow()
{
    let mut selection = Vec::new();
    let item = json!({"kind":"output","id":"1"});
    for index in 0..64
    {
        toggle(&mut selection, &json!({"kind":"network", "id":index.to_string()})).unwrap();
    }
    let original = selection.clone();
    assert!(toggle(&mut selection, &item).is_err());
    assert_eq!(selection, original);
    toggle(&mut selection, &original[0]).unwrap();
    toggle(&mut selection, &item).unwrap();
    assert!(selection.contains(&original[1]));
    toggle(&mut selection, &item).unwrap();
    assert_eq!(selection, original[1..]);
}

/// @brief 이름·길이가 같은 ZIP이라도 개정이나 출처가 달라지면 검증 결과를 옮기지 않는다.
#[test]
fn publication_uses_the_full_record_and_current_kind()
{
    let id = "777987e6-3da2-52aa-b0ff-e037cb1c23f1";
    let sha = "d".repeat(64);
    let record = json!({"package_id":id,"profile":"rfad.project-handoff/0.1","project_id":"p",
        "snapshot_id":"s","revision_id":"r","review_hash":"a".repeat(64),"artifact":{"bytes":57,"sha256":sha}});
    let mut history = json!({"project_id":"p","profile":record["profile"],"items":[record]});
    let (package, digest) = publication(&history, &record).unwrap();
    assert_eq!(package.to_string(), id);
    assert_eq!(digest, sha);
    for key in ["profile", "project_id", "snapshot_id", "package_id", "revision_id", "review_hash"]
    {
        let mut wrong = record.clone();
        wrong[key] = json!("다른 발행");
        assert!(publication(&history, &wrong).is_err(), "{key}");
    }
    let mut wrong = record.clone();
    wrong["artifact"]["bytes"] = json!(58);
    assert!(publication(&history, &wrong).is_err());
    history["items"][0]["artifact"]["sha256"] = json!("d".repeat(63));
    assert!(publication(&history, &history["items"][0]).is_err());
}

/// @brief 권한 확인과 원문 포함은 접어 쌓은 창에서는 본문, 넓은 창에서는 속성을 움직인다.
#[test]
fn sharing_controls_follow_the_actual_output_layout_after_resizing()
{
    use super::buttons::option_scroll;
    use super::super::workbench::widths;
    use gpui::{ScrollHandle, px};

    let page = ScrollHandle::new();
    let side = ScrollHandle::new();
    for (width, expected) in [(692., &page), (920., &side), (1640., &side), (919., &page)]
    {
        let active = widths(px(width)).map(|_| &side);
        assert!(std::ptr::eq(option_scroll(&page, active), expected));
    }
}

/// @brief 발행 형식·사본·공유 확인은 발행 상세와 다른 정지점을 쓰고 원래의 순서를 유지한다.
#[test]
fn handoff_options_precede_the_publication_and_keep_the_original_tab_stops()
{
    use super::buttons::OptionButton::{Archive, Handoff, Rights, Sources};
    let options = [Handoff, Archive, Sources, Rights];
    assert_eq!(options.map(|button| button.order()), [110, 111, 112, 113]);
}
