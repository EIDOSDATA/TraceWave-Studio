//! @brief 전계 예산을 그대로 복원하고 편집 단계 밖의 등록과 폐기를 거절한다.

use super::{Values, actions::Action, layout::primary, values::defaults};
use serde_json::json;

/// @brief 승인한 수치의 원래 단위를 유지하고 새 이름은 한글 글자 단위로 자른다.
#[test]
fn proposal_preserves_all_limits_and_a_valid_name()
{
    let seed = json!({"name":"나".repeat(120), "limits":{
        "max_rounds":1, "max_rules":2, "threshold_fraction":0.005,
        "memory_limit_mib":1024, "max_s11_complex_delta":2.0
    }});
    let proposed = defaults(&seed);
    let values = Values::parse(&proposed).unwrap();
    assert!(values.name.ends_with(" · 반복"));
    assert!(values.name.chars().count() <= 120);
    assert_eq!(values.limits, seed["limits"]);
    assert_eq!(seed["name"], "나".repeat(120));
}

/// @brief 허용 범위 밖 수치와 비유한 값은 각 입력 위치로 되돌린다.
#[test]
fn invalid_values_point_to_the_original_field()
{
    let fields = ["  검토  ", "5", "16", "16384", "0.005", "2"].map(str::to_owned);
    assert_eq!(Values::parse(&fields).unwrap().name, "검토");
    for (index, text) in [
        (0, "   "), (1, "6"), (1, "0"), (2, "1.5"), (2, "17"), (3, "127"),
        (3, "16385"), (4, "NaN"), (4, "-1"), (5, "inf"), (5, "0"), (5, "2.01"),
    ]
    {
        let mut changed = fields.clone();
        changed[index] = text.into();
        assert_eq!(Values::parse(&changed).unwrap_err().0, index);
    }
}

/// @brief 숨긴 단추의 실행과 이전 단계의 확인 요청은 새 연구를 만들거나 버릴 수 없다.
#[test]
fn registration_requires_a_review_and_discard_requires_confirmation()
{
    use Action::*;
    assert_eq!(Publish.resolve(false, false), None);
    assert_eq!(Publish.resolve(false, true), Some(Publish));
    assert_eq!(Publish.resolve(true, true), None);
    assert_eq!(Discard.resolve(false, true), None);
    assert_eq!(Discard.resolve(true, false), Some(Discard));
    assert_eq!(Escape.resolve(true, true), Some(Stay));
    assert_eq!(Escape.resolve(false, true), Some(Edit));
    assert_eq!(Escape.resolve(false, false), Some(Cancel));
    let _ = primary("study-new-review", "예산 검토");
}
