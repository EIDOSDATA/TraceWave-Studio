//! @brief 변경된 한계와 표본이 비교표에서 저장 키나 배열 문자열로 노출되지 않는지 검사한다.

use super::compare_fields;
use serde_json::json;

/// @brief 표시 단위만 바꾼 입력을 첫 행에 유지하고 저장 요청의 중복 키를 숨긴다.
#[test]
fn conversion_and_reason_are_not_raw_update_keys()
{
    let values = json!({"band.end.unit":"GHz"});
    let saved = json!([{"key":"band.end.value","value":"4000000000"}]);
    let frequency = ("종료 주파수".to_owned(), "4000000000 Hz".to_owned(), "4 GHz".to_owned());
    let rows = compare_fields(&saved, &values, vec![frequency.clone()], "표시 단위 확인");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0], frequency);
    assert_eq!(rows[1].2, "표시 단위 확인");
}

/// @brief 하나의 지표에서 지정 방식과 값이 동시에 바뀌어도 한 행에서 읽을 수 있다.
#[test]
fn criterion_keeps_its_operator_and_the_original_mode()
{
    let saved = json!([
        {"key":"criteria.total_efficiency.mode","value":"absent"},
        {"key":"criteria.total_efficiency.value","value":"","label":"전체 효율 한계 (1, 이상)"}
    ]);
    let changes = json!({"criteria.total_efficiency.mode":"value","criteria.total_efficiency.value":"숫자 아님"});
    let rows = compare_fields(&saved, &changes, Vec::new(), "");
    assert_eq!(rows, [("전체 효율 한계 (비율, 이상)".to_owned(), "지정 안 함".to_owned(), "숫자 아님".to_owned())]);
}

/// @brief 같은 번호에서 유지된 표본은 빼고 빈 입력과 삭제한 행을 구분한다.
#[test]
fn explicit_samples_have_distinct_row_numbers()
{
    let saved = json!([{"key":"sampling.explicit","value":["2 GHz","3 GHz","4 GHz"]}]);
    let changes = json!({"sampling.explicit":["2 GHz",""]});
    let rows = compare_fields(&saved, &changes, Vec::new(), "");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0], ("명시 표본 2번".to_owned(), "3 GHz".to_owned(), String::new()));
    assert_eq!(rows[1], ("명시 표본 3번".to_owned(), "4 GHz".to_owned(), "삭제".to_owned()));
}
