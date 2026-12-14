//! @brief 같은 격자의 해석과 재후처리 사이에 새 기록이 추가되어도 선택한 작업을 바꾸지 않는다.

use super::{DesktopRfSource, Page, Uuid};

/// @brief 검증 실행은 개정과 캠페인을 공유해도 서로 다른 작업·실행 ID를 가진다.
fn run(id: u128, phase: &str) -> DesktopRfSource
{
    DesktopRfSource
    {
        campaign: Uuid::from_u128(101),
        name: "고정 검증".to_owned(),
        case_id: "dipole-1".to_owned(),
        grid_mm: 3.0,
        phase: phase.to_owned(),
        revision: Uuid::from_u128(102),
        job: Uuid::from_u128(id),
        run: Uuid::from_u128(1000 + id),
    }
}

/// @brief 앞에 새 실행이 추가되면 순번과 이웃만 바뀐다.
#[test]
fn rf_selection_tracks_the_job_and_both_edges()
{
    let first = run(2, "postprocess");
    let last = run(1, "solve");
    let jobs = vec![first.clone(), last.clone()];
    let page = Page::select(jobs.clone(), None).unwrap();
    assert_eq!((page.position, page.count, page.previous, page.next), (1, 2, None, Some(last.job)));
    let end = Page::select(jobs, page.next).unwrap();
    assert_eq!(end.source, last);
    assert_eq!((end.previous, end.next), (Some(first.job), None));
    let recent = run(3, "solve");
    let middle = Page::select(vec![recent.clone(), first.clone(), last.clone()], end.previous).unwrap();
    assert_eq!(middle.source, first);
    assert_eq!((middle.position, middle.previous, middle.next), (2, Some(recent.job), Some(last.job)));
}

/// @brief 대상이 사라진 경우 빈 목록과 구별하며 최신 기록으로 대체하지 않는다.
#[test]
fn missing_rf_target_is_never_replaced_by_another_run()
{
    let job = run(1, "solve");
    assert!(Page::select(Vec::new(), None).err().unwrap().contains("실행이 없습니다"));
    assert!(Page::select(vec![job.clone()], Some(job.run)).err().unwrap().contains("다시 조회"));
    let page = Page::select(vec![job], None).unwrap();
    assert_eq!((page.previous, page.next), (None, None));
}
