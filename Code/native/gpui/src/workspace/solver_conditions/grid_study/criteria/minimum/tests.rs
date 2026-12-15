//! @brief 판정 기준의 경계와 현재 격자 수를 바꾸어도 합격이나 수렴을 단정하지 않는지 확인한다.

use super::minimum;

/// @brief 포트와 방사 중 더 높은 최소 수준과 실제로 부족한 개수를 함께 읽는다.
#[test]
fn preview_uses_both_minimums_without_clamping()
{
    let radiation = minimum(Some(3), Some("3"), Some("5"));
    assert!(!radiation.enough);
    assert!(radiation.text.contains("방사 최소 5수준") && radiation.text.contains("2수준 부족"));
    let port = minimum(Some(3), Some("4"), Some("3"));
    assert!(!port.enough);
    assert!(port.text.contains("포트 최소 4수준") && port.text.contains("1수준 부족"));
}

/// @brief 입력을 늘려도 도달할 수 없는 포트 기준은 상한에 잘라 맞추지 않는다.
#[test]
fn limit_above_study_capacity_is_preserved()
{
    for value in ["7", "18446744073709551615"]
    {
        let notice = minimum(Some(6), Some(value), Some("3"));
        assert!(!notice.enough);
        assert!(notice.text.contains(value) && notice.text.contains("최대 6수준"));
        assert!(!notice.text.contains("수준 구성을 조정"));
    }
}

/// @brief 정확히 필요한 만큼이거나 더 많아도 표본 수 충족과 수렴 판정은 구별한다.
#[test]
fn count_is_not_a_convergence_result()
{
    for count in 1..=6
    {
        for required in 3..=6
        {
            let value = required.to_string();
            let notice = minimum(Some(count), Some(&value), Some(&value));
            assert_eq!(notice.enough, count >= required);
            assert!(notice.text.contains("포트와 방사"));
            assert_eq!(notice.text.contains("해석 후 판정"), count >= required);
            assert_eq!(notice.text.contains("부족"), count < required);
        }
    }
}

/// @brief 잘못된 격자, 수치 오류와 조합 중인 값을 유효한 반대쪽 입력으로 대체하지 않는다.
#[test]
fn invalid_or_composing_values_have_no_confirmed_count()
{
    let grid = minimum(None, Some("3"), Some("3"));
    assert!(!grid.enough && grid.text.contains("격자 값과 순서"));
    let port = minimum(Some(4), Some("2"), Some("3"));
    assert!(!port.enough && port.text.contains("포트 판정 최소 수준을 확인"));
    for invalid in ["", "2", "3.0", "7", "조합 중"]
    {
        let radiation = minimum(Some(4), Some("3"), Some(invalid));
        assert!(!radiation.enough && radiation.text.contains("방사 판정 최소 수준을 확인"));
    }
    assert!(minimum(Some(3), Some("3"), None).text.contains("확정"));
    assert!(minimum(Some(3), None, Some("3")).text.contains("확정"));
}
