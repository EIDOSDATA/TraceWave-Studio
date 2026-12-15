//! @brief 제조 규칙의 교정 안내와 입력 원문 보존 조건을 확인한다.

use super::feedback::{limit_error, text_error};

/// @brief 미정이거나 조합 중일 때와 바꾸지 않은 저장값에는 경고가 없어야 한다.
#[test]
fn only_changed_visible_quantities_are_checked()
{
    let key = "minimum_width";
    assert!(limit_error(key, "mm", None).is_none());
    assert!(limit_error(key, "mm", Some(("0", false))).is_none());
    assert!(limit_error(key, "mm", Some(("0", true))).is_some());
    assert!(limit_error(key, "mm", Some(("0.125", true))).is_none());
}

/// @brief 잘못된 수치와 영이 허용되는 간격을 구별해 해당 칸의 안내만 바꾼다.
#[test]
fn manufacturing_guidance_explains_how_to_correct_zero()
{
    for (key, unit) in [("minimum_width", "mm"), ("maximum_via_aspect_ratio", "1")]
    {
        let error = limit_error(key, unit, Some(("0", true))).unwrap();
        assert!(error.to_string().contains("0보다 큰 값"));
    }
    assert!(limit_error("minimum_clearance", "um", Some(("0", true))).is_none());
    let error = limit_error("minimum_clearance", "um", Some(("-1", true))).unwrap();
    assert!(error.to_string().contains("0 이상"));
    assert!(limit_error("minimum_clearance", "um", Some(("길이", true))).is_some());
}

/// @brief 이름과 자료 개정, 사유는 조합이 끝나면 앞뒤 공백도 원문 길이에 포함한다.
#[test]
fn committed_rule_text_keeps_its_own_character_budget()
{
    for (key, limit) in [("name", 256), ("version", 128), ("reason", 512)]
    {
        let value = "폭".repeat(limit);
        assert!(text_error(key, None).is_none());
        assert!(text_error(key, Some("  ")).is_some());
        assert!(text_error(key, Some(&value)).is_none());
        assert!(text_error(key, Some(&format!("{value} "))).is_some());
        assert!(text_error(key, Some("자료\0개정")).is_some());
    }
}
