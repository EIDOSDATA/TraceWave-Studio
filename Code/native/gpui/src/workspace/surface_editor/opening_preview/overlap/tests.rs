//! @brief 개구의 물리 좌표, 원래 번호, 표시 해상도를 분리해 중첩 안내를 검증한다.

use super::*;

/// @brief 검토에 전달하는 것과 같은 개구 원문을 구성한다.
fn scan<const N: usize>(lines: [&str; N]) -> Scan
{
    Scan::read(&lines.map(str::to_owned))
}

/// @brief 중간 행의 Y가 미정이어도 수정할 번호와 폭·길이는 바뀌지 않는다.
#[test]
fn missing_middle_row_preserves_numbers_and_overlap_size()
{
    let result = scan(["20 25 2 3", "8 - 2 3", "21 26 2 3"]);
    assert_eq!(result.summary().as_deref(), Some("개구 1번과 3번 중첩 · 폭 1 mm · 길이 2 mm"));
    assert_eq!(result.partners(0).as_deref(), Some("3번"));
    assert!(result.partners(1).is_none());
    assert_eq!(result.partners(2).as_deref(), Some("1번"));
    assert_eq!(result.pairs[0].area, Opening::read("21 26 1 2").unwrap());
}

/// @brief 변과 꼭짓점 접촉, 십진 반올림, 음수 좌표와 분리, 잘못된 값은 경고하지 않는다.
#[test]
fn touching_edges_and_invalid_rows_have_no_area()
{
    for line in ["22 26 2 3", "21 28 2 3", "22 28 2 3", "10 12 1 3", "21 26 -1 3", "21 26 2 NaN"]
    {
        assert!(scan(["20 25 2 3", line]).summary().is_none());
    }
    assert!(scan(["0.1 -2 0.2 2", "0.3 -1 2 2"]).pairs.is_empty());
    assert!(scan(["-0.3 0 0.2 2", "-0.1 0 0.1 2"]).pairs.is_empty());
    assert!(scan(["0.3 0 1 1", "0.1 0 0.2 1"]).pairs.is_empty());
    assert!(scan(["0 0 1 1", "1 0 1e-12 1"]).pairs.is_empty());
    assert!(scan([]).summary().is_none());
}

/// @brief 도식에서 한 화소보다 작아져도 mm 단위로 판단하며 영으로 읽지 않는다.
#[test]
fn subpixel_intersection_does_not_depend_on_the_plot()
{
    let result = scan(["-1 -1 2 2", "0 0 1e-10 0.5", "3000 0 1 2"]);
    assert_eq!(result.pairs.len(), 1);
    let bounds = result.rows.iter().flatten().copied().reduce(Opening::union).unwrap();
    assert!(result.pairs[0].area.screen(bounds).is_none());
    assert!(result.summary().unwrap().contains("1.00000000e-10 mm"));
    assert_eq!(scan(["0 0 1 1", "0.99999999 0 1 1"]).pairs.len(), 1);
}

/// @brief 동일 위치, 포함과 삼중 겹침을 중복 집계하지 않고 행 삭제 뒤 다시 계산한다.
#[test]
fn nested_and_identical_rectangles_are_reported_once_per_pair()
{
    let result = scan(["-2 -2 4 4", "-1 -1 2 2", "0 0 1 1", "2 2 1 1"]);
    assert_eq!(result.pairs.len(), 3);
    assert_eq!(result.partners(1).as_deref(), Some("1번, 3번"));
    assert!(result.partners(3).is_none());
    assert!(result.summary().unwrap().contains("3쌍"));
    assert_eq!(scan(["0 0 2 2"; 8]).pairs.len(), 28);
    assert_eq!(scan(["-2 -2 4 4", "0 0 1 1"]).partners(0).as_deref(), Some("2번"));
}
