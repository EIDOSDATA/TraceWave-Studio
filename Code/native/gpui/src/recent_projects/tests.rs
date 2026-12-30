//! @brief 원본 표시용 경로와 검색·상태를 별도 검증한다.

use super::*;

#[test]
fn recent_action_expires_after_selection_filter_and_reload()
{
    let mut view = selection::Listing::default();
    view.update(vec![0, 1], Some(0));
    let rows = view.rows_id;
    let first = view.action_id;
    view.update(vec![0, 1], Some(0));
    assert_eq!(view.action_id, first);
    view.update(vec![0, 1], Some(1));
    assert_ne!(view.action_id, first);
    let second = view.action_id;
    view.update(vec![0, 1], Some(0));
    assert_ne!(view.action_id, first);
    assert_ne!(view.action_id, second);
    assert_eq!(view.rows_id, rows);

    view.update(vec![1], Some(0));
    assert_eq!(view.selected, Some(1));
    assert_ne!(view.rows_id, rows);
    let filtered = view.action_id;
    view.update(vec![], None);
    assert_eq!(view.selected, None);
    view.update(vec![1], Some(0));
    assert_ne!(view.action_id, filtered);
}

#[test]
fn terms_can_span_project_name_and_folder_without_joining_them()
{
    let query = selection::matches;
    assert!(query("IFA 원호", "이동한 위치/이전 결과", "원호 ifa  위치"));
    assert!(query("IFA 원호", "이전 결과", ""));
    assert!(!query("IFA 원호", "이전 결과", "원호이전"));
    assert!(!query("IFA 원호", "이전 결과", "원호 제외"));
}

#[test]
fn cached_time_keeps_original_offset_when_it_is_not_utc()
{
    assert_eq!(abbreviated_date("2026-12-06T02:24:03.3950166Z"), "2026-12-06 02:24 UTC");
    assert_eq!(abbreviated_date("2026-12-06T11:24:03+09:00"), "2026-12-06T11:24:03+09:00");
    assert_eq!(abbreviated_date("기록 없음"), "기록 없음");
}

#[test]
fn missing_invalid_or_locked_are_different_states()
{
    assert_eq!(project_status(DesktopRecentStatus::Missing), "경로 확인 필요");
    assert_eq!(project_status(DesktopRecentStatus::Invalid), "저장본 확인 필요");
    assert_eq!(project_status(DesktopRecentStatus::Locked), "쓰기 잠금");
    assert_eq!(project_status(DesktopRecentStatus::Available), "저장본 확인");
}
