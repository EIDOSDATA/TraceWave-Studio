//! @brief 국부 격자 비교표가 편집 전후 값과 초점을 같은 규칙에 연결하는지 확인한다.

use super::{Field, compare, initial_number};
use serde_json::json;

/// @brief 화면 없이도 반환된 입력을 구별하도록 제목을 초점 대신 사용한다.
fn field(title: &'static str, initial: &str, current: &str) -> Field<&'static str>
{
    Field
    {
        title: title.to_owned(),
        initial: initial.to_owned(),
        current: current.to_owned(),
        composing: false,
        focus: title,
    }
}

/// @brief 새 규칙도 빈 양식을 열기만 했을 때는 변경이 없으며, 대상 선택은 단독 변경이다.
#[test]
fn opening_is_clean_but_selecting_a_target_is_not()
{
    let mut rows = Vec::new();
    let empty = field("급전", "선택 안 함", "선택 안 함");
    let defaults = vec![field("X 목표 폭 (mm)", "", ""), field("우선순위", "0", "0")];
    assert_eq!(compare(0, true, empty, defaults, &mut rows), None);
    assert!(rows.is_empty());

    let selected = field("급전", "선택 안 함", "P1 · 00000000-0000-0000-0000-00000000006e");
    assert_eq!(compare(0, true, selected, Vec::new(), &mut rows), Some("급전"));
    assert_eq!(rows[0].0, "국부 격자 1번 추가 · 급전");
    assert_eq!(rows[0].1, "규칙 없음");
    assert_eq!(rows[0].2, "P1 · 00000000-0000-0000-0000-00000000006e");
}

/// @brief 폭을 비우거나 같은 숫자를 다시 표기해도 원본 ID와 해시는 한 번만 표시한다.
#[test]
fn width_removal_and_invalid_priority_keep_the_source_and_raw_text()
{
    let mut rows = Vec::new();
    let identity = "같은 이름 · 원본 ID · 개구 해시";
    let target = field("표면층 개구", identity, identity);
    let values = vec![
        field("X 목표 폭 (mm)", "0.1", ""),
        field("Y 목표 폭 (mm)", "0.2", " 0.20 "),
        field("우선순위", "0", "오류"),
    ];
    assert_eq!(compare(2, false, target, values, &mut rows), Some("X 목표 폭 (mm)"));
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].0, "국부 격자 3번 수정 · 표면층 개구");
    assert_eq!(rows[0].2, identity);
    assert_eq!(rows[1].1, "0.1");
    assert_eq!(rows[1].2, "");
    assert_eq!(rows[2].2, " 0.20 ");
    assert_eq!(rows[3].2, "오류");
    assert_eq!(initial_number(&json!(null)), "");
    assert_eq!(initial_number(&json!(0)), "0");
    assert_eq!(initial_number(&json!(0.2)), "0.2");
}

/// @brief 간극 이름보다 조합 중인 좌표에 먼저 복귀하고 원복한 값은 비교에서 뺀다.
#[test]
fn composing_coordinate_precedes_changed_name()
{
    let mut rows = Vec::new();
    let name = field("간극 이름", "기존", "수정");
    let mut coordinate = field("Z 끝 (mm)", "1", "1");
    coordinate.composing = true;
    assert_eq!(compare(1, false, name, vec![coordinate], &mut rows), Some("Z 끝 (mm)"));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].2, "수정");
}
