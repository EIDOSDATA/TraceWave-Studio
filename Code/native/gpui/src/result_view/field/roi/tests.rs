//! @brief 단면의 입력값 검증과 관심 영역을 바꿀 때 선택한 원래 표본의 위치를 대조한다.

use super::{Editor, Region, move_selection};

/// @brief 빈 좌표축은 편집을 막고, 첫 구간보다 넓은 범위는 명시적으로 조회할 수 있다.
#[test]
fn initial_and_explicit_sizes_are_distinct()
{
    assert!(Editor::new([0, 4], ["x", "y"]).is_none());
    let editor = Editor::new([73, 41], ["x", "z"]).unwrap();
    assert_eq!(editor.values(), [1, 32, 1, 32]);
    let region = editor.parse([" 3 ", "71", "2", "40"].map(Some)).unwrap();
    assert_eq!(region, Region { u_start: 2, u_count: 71, v_start: 1, v_count: 40 });
    assert!(region.fits(73, 41));
}

/// @brief 범위를 넘친 축과 조합 중인 입력을 구분해 초점을 돌리고 적용한 범위는 건드리지 않는다.
#[test]
fn invalid_draft_leaves_applied_bounds_intact()
{
    let editor = Editor::new([7, 8], ["x", "y"]).unwrap();
    for (index, text) in [(0, "0"), (1, "+3"), (2, "9"), (3, "6"), (1, ""), (3, "1.0"), (1, "9999999999999999999999")]
    {
        let mut draft = ["1", "7", "4", "5"].map(Some);
        draft[index] = Some(text);
        assert_eq!(editor.parse(draft).unwrap_err().index, index);
    }
    assert_eq!(editor.parse([Some("1"), Some("1"), None, Some("3")]).unwrap_err().index, 2);
    assert_eq!(editor.applied, Region::full(7, 8));
}

/// @brief 영역 조회 후 잘못된 시작 번호는 마지막 영역과 원래 단면의 최대점 대응을 바꾸지 않는다.
#[test]
fn invalid_start_does_not_replace_the_applied_region_or_peak()
{
    let mut editor = Editor::new([63, 24], ["x", "y"]).unwrap();
    let region = editor.parse(["21", "43", "1", "24"].map(Some)).unwrap();
    assert_eq!(move_selection(editor.applied, 767, region), Some(1000));
    editor.applied = region;
    assert_eq!(editor.parse(["999", "43", "1", "24"].map(Some)).unwrap_err().index, 0);
    assert_eq!(editor.values(), [21, 43, 1, 24]);
    assert_eq!(move_selection(editor.applied, 595, Region::full(63, 24)), Some(875));
}

/// @brief 원본의 48번째 표본을 포함하는 두 영역에서 같은 실제 좌표를 다시 선택한다.
#[test]
fn marker_tracks_source_coordinates_instead_of_flat_indices()
{
    let full = Region::full(7, 8);
    let sub = Region { u_start: 3, u_count: 3, v_start: 4, v_count: 3 };
    assert_eq!(move_selection(full, 31, sub), Some(0));
    assert_eq!(move_selection(full, 47, sub), Some(8));
    assert_eq!(move_selection(sub, 8, full), Some(47));
    for outside in [0, 30, 34, 52]
    {
        assert_eq!(move_selection(full, outside, sub), None);
    }
}
