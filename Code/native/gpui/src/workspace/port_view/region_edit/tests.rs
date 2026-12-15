//! @brief 급전 영역의 좌표 순서와 오류가 유지되는 입력 범위를 검증한다.

use super::departure::{Rejected, changed_axis};
use super::super::edit::departure::{Field, review};

/// @brief 같은 두 점은 직접 변경한 축에서 고치되 여러 축을 바꿨으면 끝 X부터 선택한다.
#[test]
fn endpoint_error_follows_the_changed_coordinate()
{
    assert_eq!(changed_axis([false; 6]), None);
    assert_eq!(changed_axis([false, false, false, false, false, true]), Some(5));
    assert_eq!(changed_axis([false, true, false, false, false, false]), Some(1));
    assert_eq!(changed_axis([true, true, false, false, true, false]), Some(4));
    assert_eq!(changed_axis([true; 6]), Some(3));
}

/// @brief 매개변수 참조를 건너뛰어도 원래 축 번호와 빈 값, 유효 자릿수를 유지한다.
#[test]
fn coordinate_review_preserves_units_raw_input_and_focus()
{
    let fields = [
        None,
        Some(Field::choice("시작 Y (mm)", "5.5", "", 1)),
        Some(Field::choice("시작 Z (mm)", "0.0", "0.0", 2)),
        None,
        None,
        Some(Field::choice("끝 Z (mm)", "1.0", "0.200", 5)),
    ];
    let (rows, focus, composing) = review(fields, Some(5)).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows[0].2.is_empty());
    assert_eq!(rows[1], ("끝 Z (mm)".to_owned(), "1.0".to_owned(), "0.200".to_owned()));
    assert_eq!(focus, 5);
    assert!(!composing);
}

/// @brief 한 축의 오류는 다른 좌표가 바뀌어도 보존하고 같은 두 점의 오류는 숨긴다.
#[test]
fn coordinate_error_matches_only_its_original_input()
{
    let mut current = [None, Some("5.5"), Some("0"), None, Some("5.5"), Some("0")];
    let mut rejected = Rejected { pair: true, index: 5, values: current.map(|item| item.map(str::to_owned)) };
    assert!(rejected.matches(current));
    current[2] = Some("1");
    assert!(!rejected.matches(current));
    rejected.pair = false;
    assert!(rejected.matches(current));
    current[5] = Some("0.200");
    assert!(!rejected.matches(current));
}
