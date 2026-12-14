//! @brief 포트 조건의 입력 원문 비교와 복귀 우선순위를 창 없이 검증한다.

use super::{Field, review};

/// @brief 시험에서는 서로 다른 표시 제목으로 각 입력의 초점을 구별한다.
fn field<'a>(title: &'a str, initial: &'a str, current: &'a str, composing: bool) -> Field<'a, &'a str>
{
    Field { title, initial, current, composing, focus: title }
}

/// @brief 같은 수의 다른 표기, 지운 수량과 기준면 앞뒤 공백을 직접 입력한 그대로 표시한다.
#[test]
fn review_preserves_units_raw_values_and_form_order()
{
    let fields = [
        Some(field("포트 저항 (Ω)", "50", "50.0", false)),
        Some(field("유효 대역 하한 (MHz)", "900", "900", false)),
        Some(field("유효 대역 상한 (GHz)", "2.40", "", false)),
        Some(field("급전 기준면", "상부", " 상부 ", false)),
    ];
    let (rows, focus, composing) = review(fields, None).unwrap();
    assert_eq!(rows, vec![
        ("포트 저항 (Ω)".to_owned(), "50".to_owned(), "50.0".to_owned()),
        ("유효 대역 상한 (GHz)".to_owned(), "2.40".to_owned(), String::new()),
        ("급전 기준면".to_owned(), "상부".to_owned(), " 상부 ".to_owned()),
    ]);
    assert_eq!(focus, "포트 저항 (Ω)");
    assert!(!composing);
}

/// @brief 매개변수 참조가 중간에 있어도 거절된 기준면을 찾아가고 읽기 전용 칸에는 초점을 주지 않는다.
#[test]
fn diagnostic_indices_include_read_only_quantities()
{
    let fields = ||
    {
        [
            Some(field("포트 저항 (Ω)", "50", "75", false)),
            None,
            Some(field("유효 대역 상한 (Hz)", "200", "100", false)),
            Some(field("급전 기준면", "상부", "", false)),
        ]
    };
    let (rows, focus, composing) = review(fields(), Some(3)).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(focus, "급전 기준면");
    assert!(!composing);
    assert_eq!(review(fields(), Some(2)).unwrap().1, "유효 대역 상한 (Hz)");
    assert_eq!(review(fields(), Some(1)).unwrap().1, "포트 저항 (Ω)");
}

/// @brief 이전 진단이 있어도 현재 조합을 먼저 마치고 입력을 원복하면 더 이상 확인하지 않는다.
#[test]
fn composition_precedes_diagnostics_even_when_text_matches()
{
    let fields = [
        Some(field("포트 저항 (Ω)", "50", "-1", false)),
        None,
        None,
        Some(field("급전 기준면", "한", "한", true)),
    ];
    let (rows, focus, composing) = review(fields, Some(0)).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(focus, "급전 기준면");
    assert!(composing);

    let restored = |marked| [None, None, None, Some(field("급전 기준면", "한", "한", marked))];
    let (rows, focus, composing) = review(restored(true), None).unwrap();
    assert!(rows.is_empty());
    assert_eq!(focus, "급전 기준면");
    assert!(composing);
    assert!(review(restored(false), Some(3)).is_none());
}
