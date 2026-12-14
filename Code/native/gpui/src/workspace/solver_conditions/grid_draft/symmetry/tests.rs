//! @brief PEC 대칭면의 축과 좌표를 각기 독립된 변경으로 비교한다.

use super::compare_plane;

/// @brief 같은 좌표에서의 축 변경과 새로 지정한 축의 빈 입력을 구분한다.
#[test]
fn compares_axis_and_cleared_position_independently()
{
    let mut rows = Vec::new();
    assert_eq!(compare_plane(Some("x"), "2", Some("y"), "2", &mut rows), Some(2));
    assert_eq!(rows, vec![("급전 PEC 대칭면".to_owned(), "X축 PEC".to_owned(), "Y축 PEC".to_owned())]);
    rows.clear();
    assert_eq!(compare_plane(None, "", Some("x"), "", &mut rows), Some(1));
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1], ("PEC 면 좌표 (mm)".to_owned(), "미정".to_owned(), String::new()));
    rows.clear();
    assert_eq!(compare_plane(None, "", None, "1.0", &mut rows), None);
    assert!(rows.is_empty());
}
