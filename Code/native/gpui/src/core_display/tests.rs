//! @brief 화면의 고정 설명을 다듬어도 요청과 원문이 바뀌지 않는지 확인한다.

use super::{caption, error, message};
use tracewave_core::Error;

/// @brief 같은 좌표는 기존 표시를 유지하고 미터 단위의 서로 다른 두 끝점을 구별한다.
#[test]
fn coordinates_keep_small_differences()
{
    assert_eq!(super::coordinate_text(1.0), "1.000000");
    for value in [0.018250135, 0.018250136, -0.0000001, 1.0000001]
    {
        assert_eq!(super::coordinate_text(value).parse::<f64>(), Ok(value));
    }
}

/// @brief 세 단위로 읽은 좌표와 폭이 요약과 속성에서 같아야 하며, 환산 잡음은 긴 숫자로 늘리지 않는다.
#[test]
fn selection_coordinates_and_width_agree_in_each_display_unit()
{
    use tracewave_core::LengthDisplayUnit;

    for unit in LengthDisplayUnit::CHOICES
    {
        for meters in [0.018250135, 0.007250091, 0.016250129, 0.008500096, 0.000200123, -1.25e-14]
        {
            let original = meters * 1000.;
            let display = unit.from_mm(original);
            let read = |places| super::drawing_length(display, places).parse::<f64>().unwrap();
            assert_eq!(read(3), read(4));
            assert!((unit.to_mm(read(4)) - original).abs() <= original.abs() * 4. * f64::EPSILON);
        }
    }
    assert_eq!(super::drawing_length(0.026000000000000002 * 1000., 4), "26.0000");
    assert_eq!(super::drawing_length(0.018250135, 3), "0.018250135");
    assert_eq!(super::drawing_length(0., 3), "0.000");
}

/// @brief 키와 표제가 모두 일치할 때만 표시 이름을 바꾼다.
#[test]
fn caption_requires_both_key_and_title()
{
    assert_eq!(caption("start.0.value", "시작점 / x 값"), "시작점 X 값");
    assert_eq!(caption("start.1.value", "시작점 / x 값"), "시작점 / x 값");
    assert_eq!(caption("measurement_calibration", "측정 / 교정 조건"), "측정 및 교정 조건");
    assert_eq!(caption("name", "측정 / 교정 조건"), "측정 / 교정 조건");
    let source = "Renesas ZOR / 2.4 GHz";
    assert_eq!(caption("vendor_renesas_zor", source), "Renesas ZOR · 2.4 GHz");
    assert_eq!(caption("vendor_renesas_ifa", source), source);
}

/// @brief 포트와 회로의 표준 진단은 표시 값만 바꾸고 덧붙인 원문은 그대로 둔다.
#[test]
fn message_needs_an_exact_match()
{
    let original = "CSV S/Z/Y와 단위 1/ohm/S가 일치해야 합니다.";
    assert_eq!(message(original), "CSV 단위는 S에 1, Z에 ohm, Y에 S를 지정해야 합니다.");
    let extended = format!("{original} 원문 A/B");
    assert_eq!(message(&extended), extended.as_str());
    assert_eq!(message("비아/pad의 net이 미정입니다."), "비아 또는 pad의 net이 미정입니다.");
}

/// @brief 코드와 경로를 유지하고 화면 표시 뒤에도 직렬화에 쓰는 원래 오류는 그대로 둔다.
#[test]
fn field_context_keeps_raw_error()
{
    let source = Error::FieldContext
    {
        path: "settings/limit",
        cause: Box::new(Error::Unit("주파수는 숫자와 Hz/kHz/MHz/GHz 단위를 입력하십시오.")),
    };
    let before = source.to_string();
    assert_eq!(error(&source), "E_UNIT 주파수는 숫자와 Hz, kHz, MHz, GHz 단위 중 하나를 입력하십시오.");
    assert_eq!(source.to_string(), before);
    assert!(matches!(source, Error::FieldContext { path: "settings/limit", .. }));
}

/// @brief 별도 코드가 있는 진단의 세부 정보와 외부 입출력 실패 원문은 바꾸지 않는다.
#[test]
fn keep_details_and_io_messages()
{
    let text = "시작점과 끝점에는 X/Y 좌표가 필요합니다.";
    let source = Error::Diagnostic
    {
        code: "E_SCHEMA",
        message: text,
        details: serde_json::json!({"field_path":"geometry/1"}),
    };
    assert_eq!(error(&source), "E_SCHEMA 시작점과 끝점에는 X와 Y 좌표가 필요합니다.");
    let external = Error::Io(std::io::Error::other(text));
    assert_eq!(error(&external), external.to_string());
}

/// @brief 출처, 단위, 식, 주소와 사용자 입력은 고정 설명이 아니다.
#[test]
fn retain_user_sources_units_and_formulas()
{
    for original in ["A/B", "설계 / 실험", "projects/이름", "S/m", "1/4", "x - w / 2", "rfad.project/0.6",
        "https://example.invalid/a/b", "CC2511 USB Dongle 1.3 / AN043", "단일 ODB++ matrix/matrix가 필요합니다."]
    {
        assert_eq!(message(original), original);
        assert_eq!(caption("name", original), original);
    }
}
