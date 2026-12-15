//! @brief 표면층 개구의 이동과 같은 치수로 편집할 때 원본 출처를 보존한다.

use super::*;

/// @brief 같은 좌표의 매개변수와 서로 다른 출처가 줄 번호를 따라 이동하지 않도록 한다.
#[test]
fn opening_identity_follows_unchanged_rectangle()
{
    let document = json!({"parameters":{"p":{"quantity":{"dimension":"length","value_si":0.002}}}});
    let mut old = changed_openings(&document, &json!([]), "1 1 2 3\n1 4 2 3", "원본").unwrap();
    old[1]["width"] = json!({"parameter_id":"p","source_refs":["설계 원문"]});
    let retained = changed_openings(&document, &old, "1 4 2 3", "첫 행 삭제").unwrap();
    assert_eq!(retained[0], old[1]);
    let moved = changed_openings(&document, &old, "1 4 2 3\n1 1 2 3", "순서 변경").unwrap();
    assert_eq!(moved, json!([old[1],old[0]]));
    let inserted = changed_openings(&document, &old, "1 1 2 3\n1 5 2 3\n1 4 2 3", "중간 삽입").unwrap();
    assert_eq!(inserted[2], old[1]);
    assert!(inserted[1]["width"].get("parameter_id").is_none());
    assert_eq!(inserted[1]["width"]["source_refs"].as_array().unwrap().len(), 1);
}

/// @brief 앞 행을 뒤 행과 똑같이 고쳐도 뒤 행의 매개변수와 출처가 앞으로 옮겨지지 않는다.
#[test]
fn unchanged_parameterized_row_survives_an_earlier_duplicate()
{
    let document = json!({"parameters":{"p":{"quantity":{"dimension":"length","value_si":0.002}}}});
    let mut original = changed_openings(&document, &json!([]), "20 25 2 3\n8 - 2 3\n21 26 2 3", "첫 입력").unwrap();
    original[2]["width"] = json!({"parameter_id":"p","source_refs":["셋째 행 실측"]});
    let changed = changed_openings(&document, &original, "21 26 2 3\n8 - 2 3\n21 26 2 3", "첫 행 이동").unwrap();
    assert_eq!(changed[2], original[2]);
    assert_eq!(changed[1], original[1]);
    assert_eq!(changed[0]["width"], original[0]["width"]);
    assert_eq!(changed[0]["x"]["source_refs"], json!(["사용자 변경 사유: 첫 입력", "사용자 변경 사유: 첫 행 이동"]));
    let reopened = changed_openings(&document, &changed, "21 26 2 3\n8 - 2 3\n21 26 2 3", "재검토").unwrap();
    assert_eq!(reopened, changed);
}
