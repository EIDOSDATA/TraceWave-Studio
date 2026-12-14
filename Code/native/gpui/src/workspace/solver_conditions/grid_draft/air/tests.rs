//! @brief 공기 격자의 원문 비교와 지정 취소 후 반영 항목을 검증한다.

use super::compare_air;

/// @brief 단위와 공백을 보존하고 지정 취소로 숨긴 임시 숫자는 반영값으로 표시하지 않는다.
#[test]
fn preserves_input_spelling_and_reports_only_the_active_policy()
{
    let initial = ["0.25".to_owned(), "1.2".to_owned()];
    let mut rows = Vec::new();
    assert_eq!(compare_air(true, &initial, true, [" 0.250 ", "1.2"], &mut rows), Some(0));
    assert_eq!(rows, vec![("공기 셀 폭 (mm)".to_owned(), "0.25".to_owned(), " 0.250 ".to_owned())]);
    rows.clear();
    assert_eq!(compare_air(true, &initial, false, ["40", "1.8"], &mut rows), Some(0));
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].2, "공기 격자 미정");
    assert_eq!(rows[1].2, "미정");
    assert_eq!(rows[2].2, "미정");
    rows.clear();
    assert_eq!(compare_air(false, &initial, false, ["40", "1.8"], &mut rows), None);
    assert!(rows.is_empty());
}
