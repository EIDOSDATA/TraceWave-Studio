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

/// @brief 폴더의 띄어쓰기와 두 경로 구분자를 검색에서만 맞추고 원본과 다른 폴더를 구별한다.
#[test]
fn korean_folder_terms_match_across_windows_path_separators()
{
    let name = "검수 복구 후보와 과거 S11";
    let path = r"C:\설계\측정 12 VHF\이전 결과";
    for query in ["측정12 vhf/이전결과 S11", r"과거s11 측정12VHF\이전", "측정  12 vhF 이전", "  "]
    {
        assert!(selection::matches(name, path, query), "{query}");
    }
    for query in ["측정 04 UHF", "측정12 vhf/다른결과", "s11설계", "측정12이전결과"]
    {
        assert!(!selection::matches(name, path, query), "{query}");
    }
    assert!(selection::matches(name, "측정 04 UHF/이전 결과", r"측정04 uhf\이전결과"));
}

/// @brief 조합과 커서 이동은 필터를 바꾸지 않고 공백만 고친 확정 검색도 이전 열기와 행을 만료한다.
#[test]
fn committed_query_expires_previous_actions_even_when_rows_match()
{
    let mut view = selection::Listing::default();
    let initial = "측정 04 UHF";
    view.commit_query(Some(initial));
    assert_eq!(view.update(vec![3], Some(11)), Some(0));
    let original = (view.rows_id, view.action_id);
    view.commit_query(None);
    assert_eq!(view.query, initial);
    view.commit_query(Some(initial));
    assert_eq!((view.rows_id, view.action_id), original);
    for query in ["측정04 uhf", "  측정04  uhf  ", initial]
    {
        let previous = (view.rows_id, view.action_id);
        view.commit_query(Some(query));
        assert_eq!(view.update(vec![3], Some(11)), None);
        assert_eq!(view.selected, Some(3));
        assert_ne!(previous.0, view.rows_id);
        assert_ne!(previous.1, view.action_id);
        assert_ne!(original.0, view.rows_id);
        assert_ne!(original.1, view.action_id);
    }
    view.commit_query(Some(""));
    assert_eq!(view.update((0..12).collect(), Some(11)), Some(11));
}

/// @brief 경로 선택 방식과 실행 중인 코어 버전만 표시한다. 지정한 경로의 연결을 추정하지 않는다.
#[test]
fn startup_reports_worker_selection_without_claiming_a_response()
{
    let mut paths = tracewave_core::DesktopRuntimePaths::default();
    let [core, cad, solver] = layout::environment_lines(&paths);
    assert!(core.contains(tracewave_core::DesktopRuntimeCheck::core_version()));
    assert_eq!(cad, "CAD · 자동 검색");
    assert_eq!(solver, "openEMS · 자동 검색");
    paths.cad = Some(PathBuf::from("한글 경로/CAD.exe"));
    let [_, cad, solver] = layout::environment_lines(&paths);
    assert_eq!(cad, "CAD · 직접 지정");
    assert_eq!(solver, "openEMS · 자동 검색");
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
