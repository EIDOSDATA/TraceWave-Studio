//! @brief 독립 손실 기록의 전환, 잔차 원문과 이탈 확인의 복귀 위치를 검사한다.

use super::{Comparison, Target, compare, return_target};

/// @brief 확인창의 항목 이름과 양쪽 원문을 만든다.
fn row(title: &str, before: &str, after: &str) -> Comparison
{
    (title.to_owned(), before.to_owned(), after.to_owned())
}

/// @brief 이름을 우선하고 기록을 켰을 때만 사용되는 잔차를 표시한다.
#[test]
fn loss_review_matches_visible_order()
{
    let (rows, first) = compare(false, "", " 새 조건 ", true, "2.5e-3");
    assert_eq!(first, Some(Target::Name));
    assert_eq!(rows, [
        row("새 조건 이름", "", " 새 조건 "),
        row("독립 손실 기록", "기록 안 함", "기록"),
        row("최대 상대 잔차", "해당 없음", "2.5e-3"),
    ]);
    let (rows, first) = compare(true, "0.0025", "", false, "남은 입력");
    assert_eq!(first, Some(Target::Recording(0)));
    assert_eq!(rows, [
        row("독립 손실 기록", "기록", "기록 안 함"),
        row("최대 상대 잔차", "0.0025", "해당 없음"),
    ]);
}

/// @brief 기록 여부와 잔차를 되돌리면 숨은 값은 이탈 확인의 대상에서 제외한다.
#[test]
fn loss_review_ignores_hidden_and_restored_inputs()
{
    assert_eq!(compare(false, "", "", false, "변경 후 끈 값"), (Vec::new(), None));
    assert_eq!(compare(true, "0.01", "", true, "0.01"), (Vec::new(), None));
    let (rows, first) = compare(false, "", "새 이름", false, "0.001");
    assert_eq!(first, Some(Target::Name));
    assert_eq!(rows, [row("새 조건 이름", "", "새 이름")]);
}

/// @brief 빈 입력은 공통 표시기가 변환하고 0과 지수, 공백 및 잘못된 상태 문구는 원문으로 남는다.
#[test]
fn loss_review_preserves_zero_empty_and_raw_values()
{
    let mut seen = Vec::new();
    for input in ["", " ", "0", "0.0", "1e-3", " 1e-3 ", "해당 없음", "빈 입력", "입력 원문 「빈 입력」"]
    {
        let (rows, first) = compare(false, "", "", true, input);
        assert_eq!(first, Some(Target::Recording(1)));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].1, "해당 없음");
        assert!(rows[1].2.contains(input));
        assert!(!seen.contains(&rows));
        seen.push(rows);
    }
    let (rows, first) = compare(true, "0.001", "", true, "1e-3");
    assert_eq!(first, Some(Target::Residual));
    assert_eq!(rows, [row("최대 상대 잔차", "0.001", "1e-3")]);
}

/// @brief 조합이 끝나지 않으면 변경 행이 없어도 복귀하고 수정한 뒤에는 과거 오류 위치를 버린다.
#[test]
fn loss_review_prioritizes_composition_then_matching_rejection()
{
    let (rows, first) = compare(false, "", "조건", true, "0");
    let rejected = (rows.clone(), Target::Residual);
    let composing = Some(Target::Name);
    assert_eq!(return_target(composing, None, &[], None), composing);
    assert_eq!(return_target(composing, Some(&rejected), &rows, first), composing);
    assert_eq!(return_target(None, Some(&rejected), &rows, first), Some(Target::Residual));
    let (updated, first) = compare(false, "", "조건", true, "0.01");
    assert_eq!(return_target(None, Some(&rejected), &updated, first), Some(Target::Name));
    assert_eq!(return_target(None, Some(&rejected), &[], None), None);
}
