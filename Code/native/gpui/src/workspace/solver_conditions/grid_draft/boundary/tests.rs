//! @brief 경계 미정과 지원하지 않는 원문을 구분하고 부분 설정을 저장하지 않는다.

use super::*;
use serde_json::json;

/// @brief 기존 혼합 경계의 축별 최소·최대 순서와 생략한 원문을 유지한다.
#[test]
fn keeps_all_six_faces_or_the_unspecified_origin()
{
    let faces = ["PEC", "MUR", "PML_8", "PML_8", "PML_8", "PMC"];
    assert_eq!(complete(saved(&json!(faces)).unwrap()).unwrap(), Some(faces));
    assert_eq!(complete(saved(&Value::Null).unwrap()).unwrap(), None);
    let mut partial = faces.map(Some);
    for i in 0..5
    {
        partial[i] = None;
        assert!(matches!(complete(partial), Err(Error::FieldContext { path: FIELD_PATH, .. })));
    }
}

/// @brief 원문 값이 불완전하거나 미지원이면 묵시적으로 미정으로 바꾸지 않는다.
#[test]
fn rejects_incomplete_or_unknown_source()
{
    for raw in [json!(["PEC", "MUR"]), json!(["PEC", "MUR", "PML_8", "PML_8", "PML_8", "PML_4"]),
        json!(["PEC", "MUR", "PML_8", "PML_8", "PML_8", null])]
    {
        assert!(matches!(saved(&raw), Err(Error::FieldContext { path: FIELD_PATH, .. })));
    }
}
