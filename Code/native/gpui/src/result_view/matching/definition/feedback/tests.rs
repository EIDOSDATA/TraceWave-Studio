//! @brief 외부 회로의 오류 종류에 따라 실제 교정할 첫 수량을 선택하는지 검증한다.

use super::*;

/// @brief 코어가 반환하는 SI 수량과 명시적인 미정을 만든다.
fn quantity(value: Option<f64>) -> Result<Value>
{
    Ok(json!({"quantity": {"value_si": value}}))
}

/// @brief 마지막 저항의 숫자 형식이 잘못되면 그보다 앞에 있는 음수는 다음 검토에서 다룬다.
#[test]
fn conversion_finds_the_last_invalid_number_before_testing_positivity()
{
    let mut values = (0..16).map(|_| quantity(Some(0.5))).collect::<Vec<_>>();
    values[0] = quantity(Some(-5.0));
    values[15] = Err(Error::Schema("입력 형식"));
    let (index, advice) = rejected_row("quantity.text", values).unwrap();
    assert_eq!(index, 15);
    assert!(advice.contains("숫자"));
}

/// @brief 비워 둔 미정은 건너뛰고 연결 순서에서 첫 0 또는 음수만 선택한다.
#[test]
fn missing_is_distinct_from_zero_and_negative_values()
{
    for value in [0.0, -0.25]
    {
        let values = [quantity(None), quantity(Some(0.5)), quantity(Some(value)), quantity(Some(-3.0))];
        let (index, advice) = rejected_row("definition.elements.value", values).unwrap();
        assert_eq!(index, 2);
        assert!(advice.contains("0보다 큰 값"));
    }
    assert!(rejected_row("definition.elements.value", [quantity(None), quantity(Some(0.5))]).is_none());
}

/// @brief 개정 충돌이나 다른 필드의 진단에 수량 초점을 연결하지 않는다.
#[test]
fn unrelated_diagnostics_do_not_select_a_value()
{
    assert!(rejected_row("definition.elements.name", [Err(Error::Schema("이름"))]).is_none());
    assert!(rejected_row("quantity.text", [Err(Error::Conflict("개정"))]).is_none());
    assert!(rejected_row("definition.elements.value", [Err(Error::Schema("형식"))]).is_none());
    assert!(rejected_row("quantity.value_si", [Err(Error::Unit("단위"))]).is_some());
    assert!(rejected_row("quantity.text", [Err(Error::Resource("범위"))]).is_some());
}

/// @brief 단위 변경이나 다른 잘못된 입력은 오류로 남고 유효한 수량과 미정은 경고를 해제한다.
#[test]
fn rejected_input_follows_the_current_display_text_and_si_value()
{
    let negative = Rejection::recheck("-0.005", quantity(Some(-5.0))).unwrap();
    assert_eq!(negative.text, "-0.005");
    assert!(negative.advice.contains("0보다 큰 값"));
    assert!(Rejection::recheck("0", quantity(Some(0.0))).is_some());
    assert!(Rejection::recheck("0.0005", quantity(Some(0.5))).is_none());
    assert!(Rejection::recheck("", quantity(None)).is_none());
    let format = Rejection::recheck("abc", Err(Error::Schema("형식"))).unwrap();
    assert!(format.advice.contains("숫자"));
    let length = Rejection::recheck(&"9".repeat(129), Err(Error::Schema("길이"))).unwrap();
    assert!(length.advice.contains("128자"));
}
