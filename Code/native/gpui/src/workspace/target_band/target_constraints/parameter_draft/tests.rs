//! @brief 매개변수 경계의 교정 순서와 확정된 값의 단위 비교를 검증한다.

use super::Issues;

/// @brief 한쪽만 수정하면 그쪽으로, 양쪽을 수정하면 마지막으로 바꾼 칸으로 복귀한다.
#[test]
fn inverted_bounds_focus_the_changed_side()
{
    for (lower, upper, last, first) in [(true, false, 1, 0), (false, true, 0, 1),
        (true, true, 0, 0), (true, true, 1, 1)]
    {
        let issues = Issues::inspect("length", [Some(0.029), Some(0.028)],
            [Some(("29", lower)), Some(("28", upper))], ["mm"; 2], Some("교정"), last);
        assert!(issues.order.is_some());
        assert_eq!(issues.first, Some(first));
        assert!(issues.reason.is_none());
    }
}

/// @brief 수정하지 않은 쪽은 반올림된 표시값 대신 저장 원문으로 비교한다.
#[test]
fn comparison_keeps_original_precision_and_allows_equal_bounds()
{
    for (upper, inverted) in [(0.0012499999999, true), (0.00125, false)]
    {
        let issues = Issues::inspect("length", [None, Some(upper)],
            [Some(("1.25", true)), Some(("1250", false))], ["mm", "um"], Some("교정"), 0);
        assert_eq!(issues.order.is_some(), inverted);
    }
}

/// @brief 잘못된 숫자와 빈 사유는 모두 알리고 순서 검사는 두 값이 확정될 때까지 보류한다.
#[test]
fn invalid_numbers_and_reason_are_independent()
{
    let issues = Issues::inspect("length", [None; 2], [Some(("길이", true)), Some(("", true))],
        ["mm"; 2], Some("  "), 1);
    assert!(issues.numbers.iter().all(Option::is_some));
    assert!(issues.reason.is_some());
    assert!(issues.order.is_none());
    assert_eq!(issues.first, Some(0));
}

/// @brief 숨기거나 조합 중인 칸의 저장값을 현재 입력과 비교하지 않는다.
#[test]
fn inactive_or_composing_inputs_have_no_diagnostic()
{
    let issues = Issues::inspect("dimensionless", [Some(1.0), None],
        [None, Some(("-2", true))], ["1"; 2], None, 1);
    assert!(issues.order.is_none());
    assert!(issues.reason.is_none());
    assert_eq!(issues.first, None);
}
