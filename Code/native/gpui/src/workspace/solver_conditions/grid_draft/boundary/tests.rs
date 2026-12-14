//! @brief 경계 미정과 지원하지 않는 원문을 구분하고 부분 설정을 저장하지 않는다.

use super::*;
use serde_json::json;

/// @brief 미정에서 일부 면만 지정한 경우와 다시 미정으로 되돌린 경우를 구분한다.
#[test]
fn compares_partial_faces_without_filling_the_remaining_ones()
{
    let original = [None; FACES.len()];
    let mut draft = original;
    draft[5] = Some("PEC");
    draft[1] = Some("MUR");
    let mut rows = Vec::new();
    assert!(compare_faces(original, draft, &mut rows));
    assert_eq!(rows, vec![
        ("X 최대 경계".to_owned(), "미정".to_owned(), "MUR".to_owned()),
        ("Z 최대 경계".to_owned(), "미정".to_owned(), "PEC".to_owned()),
    ]);
    assert!(!compare_faces(original, original, &mut rows));
    assert_eq!(rows.len(), 2);
}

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

/// @brief 같은 면에 머무르면 참조를 유지하고 왕복·재개·새 초안에서는 이전 요청을 받지 않는다.
#[test]
fn preserves_only_uninterrupted_face_commands()
{
    let mut selection = Selection::new(0);
    let first = selection;
    selection.select(0);
    assert!(selection == first);
    selection.select(1);
    assert_ne!(selection.id(), first.id());
    selection.select(0);
    assert_ne!(selection.id(), first.id());
    assert!(selection != Selection::new(0));
}

/// @brief 오류 면에 이미 있어도 직전 명령이 오류를 지울 수 없도록 새 경로를 만든다.
#[test]
fn rejects_previous_commands_even_on_the_first_missing_face()
{
    let mut selection = Selection::new(4);
    let mut values = [None; FACES.len()];
    values[0] = Some("PEC");
    selection.reject(values);
    assert_eq!(selection.face, 1);
    let first_error = selection;
    selection.reject(values);
    assert_eq!(selection.face, 1);
    assert!(selection != first_error);
}
