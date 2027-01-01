//! @brief 원본 표시용 경로와 검색·상태를 별도 검증한다.

use super::*;

#[test]
fn recent_action_expires_after_selection_filter_and_reload()
{
    let mut view = selection::Listing::default();
    assert_eq!(view.update(vec![0, 1], Some(0)), Some(0));
    let rows = view.rows_id;
    let first = view.action_id;
    assert_eq!(view.update(vec![0, 1], Some(0)), None);
    assert_eq!(view.action_id, first);
    assert_eq!(view.update(vec![0, 1], Some(1)), None);
    assert_ne!(view.action_id, first);
    let second = view.action_id;
    assert_eq!(view.update(vec![0, 1], Some(0)), None);
    assert_ne!(view.action_id, first);
    assert_ne!(view.action_id, second);
    assert_eq!(view.rows_id, rows);

    assert_eq!(view.update(vec![1], Some(0)), Some(0));
    assert_eq!(view.selected, Some(1));
    assert_ne!(view.rows_id, rows);
    let filtered = view.action_id;
    assert_eq!(view.update(vec![], None), None);
    assert_eq!(view.selected, None);
    assert_eq!(view.update(vec![1], Some(0)), Some(0));
    assert_ne!(view.action_id, filtered);
}

/// @brief 검색란을 떠나지 않아도 필터 해제 시 원래 끝 행을 보여 주고 다음 프레임에는 스크롤을 간섭하지 않는다.
#[test]
fn clearing_search_reveals_the_remembered_row_once()
{
    let mut view = selection::Listing::default();
    let all = || (0..12).collect::<Vec<_>>();
    assert_eq!(view.update(all(), Some(11)), Some(11));
    assert_eq!(view.update(vec![3, 9], Some(11)), Some(0));
    assert_eq!(view.selected, Some(3));
    assert_eq!(view.update(vec![], Some(11)), None);
    assert_eq!(view.selected, None);
    assert_eq!(view.update(all(), Some(11)), Some(11));
    assert_eq!(view.selected, Some(11));
    assert_eq!(view.update(all(), Some(11)), None);
    assert_eq!(view.update(vec![3, 9, 11], Some(11)), Some(2));
    assert_eq!(view.selected, Some(11));
}

/// @brief 일반 배치에서 비초점 선택 막대와 인접 면의 상대 휘도를 반올림 없이 대조한다.
#[test]
fn selected_row_mark_has_contrast_without_focus()
{
    let luminance = |color: u32| {
        let linear = |shift: u32| {
            let c = f64::from((color >> shift) & 255) / 255.;
            if c <= 0.04045
            {
                c / 12.92
            }
            else
            {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
    };
    for fill in [layout::SELECTED_FILL, 0xffffff, 0xdceaf8]
    {
        assert!((luminance(fill) + 0.05) / (luminance(layout::BLUE) + 0.05) >= 3.);
    }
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
    assert_eq!(abbreviated_date("2026-12-04T00:07:55.698052+00:00"), "2026-12-04 00:07 UTC");
    assert_eq!(abbreviated_date("2026-12-04T00:07:55Z"), "2026-12-04 00:07 UTC");
    assert_eq!(abbreviated_date("2026-12-04T00:07:55-00:00"), "2026-12-04T00:07:55-00:00");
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
