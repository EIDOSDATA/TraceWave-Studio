//! @brief 선택된 작업의 페이지, 개정, 실제 종료와 원본 열기 조건을 검증한다.

use super::selection::{Page, Source, can_cancel, cancel_state, matches_detail, revision_relation, source};
use super::{Filter, PAGE_SIZE, event_details, row_action};
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 입력과 실행이 모두 다른 작업의 표시용 행을 만든다.
fn job(n: u128) -> Value
{
    json!({
        "id":Uuid::from_u128(n), "run_id":Uuid::from_u128(100 + n), "revision":Uuid::from_u128(200 + n),
        "state":"completed", "can_cancel":false, "active":false, "output_ready":false, "cad_ready":false
    })
}

/// @brief 실행 중인 행이 앞쪽에 추가돼도 원래 선택이 있는 페이지를 유지한다.
#[test]
fn selected_job_follows_its_id_across_pages_and_filter_exit()
{
    let selected = Uuid::from_u128(12);
    let mut jobs = (1..=14).map(job).collect::<Vec<_>>();
    let page = Page::read(&jobs, Filter::All, 0, Some(selected));
    assert_eq!(page.selected_row, Some(PAGE_SIZE - 1));
    assert_eq!(page.adjacent(true), Some(PAGE_SIZE));
    let mut running = job(20);
    running["state"] = json!("running");
    running["active"] = json!(true);
    jobs.insert(0, running);
    let page = Page::read(&jobs, Filter::All, 0, Some(selected));
    assert_eq!(page.offset, PAGE_SIZE);
    assert_eq!(page.selected_row, Some(0));
    assert_eq!(page.rows[0]["id"], json!(selected));
    assert_eq!(page.adjacent(false), Some(0));
    assert_eq!(page.adjacent(true), None);
    let active = Page::read(&jobs, Filter::Active, PAGE_SIZE, Some(selected));
    assert_eq!(active.count, 1);
    assert_eq!(active.selected_row, None);
    assert_eq!(active.selected.unwrap()["id"], json!(selected));
    let finished = Page::read(&jobs, Filter::Finished, PAGE_SIZE, Some(selected));
    assert_eq!(finished.offset, 0);
    assert_eq!(finished.selected_row, Some(PAGE_SIZE - 1));
}

/// @brief 빈 작업 목록은 이전에 선택한 행과 페이지를 유지하지 않는다.
#[test]
fn empty_page_clears_missing_job_and_offset()
{
    let empty = Page::read(&[], Filter::Active, usize::MAX, Some(Uuid::from_u128(5)));
    assert!(empty.rows.is_empty());
    assert!(empty.selected.is_none());
    assert_eq!(empty.offset, 0);
}

/// @brief 요청 접수와 종료, 강제 중단을 서로 구분하고 늦은 명령으로 중복 취소하지 않는다.
#[test]
fn a_pending_cancellation_stays_active_without_a_second_request()
{
    let mut row = job(1);
    row["active"] = json!(true);
    row["can_cancel"] = json!(true);
    for state in ["queued", "preparing", "running", "postprocessing"]
    {
        row["state"] = json!(state);
        assert!(can_cancel(&row));
    }
    row["can_cancel"] = json!(false);
    assert!(!can_cancel(&row));
    row["can_cancel"] = json!(true);
    row["state"] = json!("cancel_requested");
    assert!(Filter::Active.includes(&row));
    assert!(!can_cancel(&row));
    assert_eq!(cancel_state(&row), "취소 요청 접수 · 종료 확인 대기");
    assert_eq!(row_action(&row), "상세 · 종료 대기");
    row["state"] = json!("cancelled");
    row["active"] = json!(false);
    assert!(!can_cancel(&row));
    assert_eq!(cancel_state(&row), "취소 처리 완료");
    row["state"] = json!("interrupted");
    assert_eq!(cancel_state(&row), "중단 기록 · 취소 불가");
    let event = json!({"state":"interrupted","process_id":14748});
    assert!(!event_details(&event).contains("프로세스 종료 확인"));
}

/// @brief 현재 편집과 마지막 저장이 달라도 과거 실행 입력을 바꾸지 않는다.
#[test]
fn input_saved_and_current_revisions_are_distinct()
{
    let mut row = job(1);
    let input = Uuid::from_u128(201);
    let newer = Uuid::from_u128(202);
    assert_eq!(revision_relation(&row, input, input), "현재 편집과 같은 입력");
    assert_eq!(revision_relation(&row, newer, input), "마지막 저장과 같은 입력 · 현재 편집 변경");
    assert_eq!(revision_relation(&row, newer, newer), "과거 개정의 입력");
    row["revision"] = Value::Null;
    assert_eq!(revision_relation(&row, newer, newer), "작업 입력 개정 미기록");
}

/// @brief 같은 개정의 다른 작업이나 다른 실행, 이전 시점의 응답을 선택 작업에 붙이지 않는다.
#[test]
fn selection_requires_the_same_job_run_and_latest_state()
{
    let row = job(1);
    let detail = json!({"job_id":row["id"],"state":"completed",
        "events":[{"state":"queued","run_id":row["run_id"]},{"state":"completed","run_id":row["run_id"]}]});
    assert!(matches_detail(&row, &detail));
    let mut changed = detail.clone();
    changed["job_id"] = json!(Uuid::from_u128(2));
    assert!(!matches_detail(&row, &changed));
    changed = detail.clone();
    changed["events"][1]["run_id"] = json!(Uuid::from_u128(102));
    assert!(!matches_detail(&row, &changed));
    changed = detail.clone();
    changed["events"][1]["state"] = json!("running");
    assert!(!matches_detail(&row, &changed));
    assert!(!matches_detail(&row, &Value::Null));
}

/// @brief 이전 해석에는 같은 실행만, CAD와 출력에는 같은 작업만 연결한다.
#[test]
fn cancelled_or_ambiguous_jobs_never_open_old_artifacts()
{
    let mut row = job(1);
    let id = Uuid::from_u128(1);
    row["solver_run"] = json!(Uuid::from_u128(101));
    assert_eq!(source(&row), Some(Source::Solver(Uuid::from_u128(101))));
    row["solver_run"] = json!(Uuid::from_u128(102));
    assert_eq!(source(&row), None);
    row["solver_run"] = Value::Null;
    row["cad_ready"] = json!(true);
    assert_eq!(source(&row), Some(Source::Cad(id)));
    row["output_ready"] = json!(true);
    assert_eq!(source(&row), None);
    row["cad_ready"] = json!(false);
    assert_eq!(source(&row), Some(Source::Output(id)));
    for state in ["cancel_requested", "cancelled", "interrupted", "failed"]
    {
        row["state"] = json!(state);
        assert_eq!(source(&row), None);
    }
}

/// @brief 첫 파일을 단추 옆에서 먼저 표시한 뒤에도 등록 순번과 해시가 누락되거나 중복되지 않는다.
#[test]
fn expanded_artifacts_keep_original_indices_and_missing_values()
{
    let mut files = (0..27).map(|i| json!({
        "role":"log", "uri":format!("runs/{i}.txt"), "bytes":i, "sha256":format!("{i:064x}")
    })).collect::<Vec<_>>();
    files[26] = json!({"role":"raw", "uri":"runs/raw.bin"});
    let mut rows = super::detail::artifact_rows(&files);
    let (index, description, digest) = rows.next().unwrap();
    assert_eq!(index, 0);
    assert_eq!(description, "log · runs/0.txt · 0바이트");
    assert_eq!(digest, Some(format!("SHA-256 {:064x}", 0)));
    for i in 1..26
    {
        let (index, description, digest) = rows.next().unwrap();
        assert_eq!(index, i);
        assert_eq!(description, format!("log · runs/{i}.txt · {i}바이트"));
        assert_eq!(digest, Some(format!("SHA-256 {i:064x}")));
    }
    assert_eq!(rows.next(), Some((26, "raw · runs/raw.bin · 크기 미기록".to_owned(), None)));
    assert_eq!(rows.next(), None);
    assert_eq!(super::detail::artifact_rows(&[]).next(), None);
}
