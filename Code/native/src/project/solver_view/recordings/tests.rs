//! @brief 저장 개정의 결과 목록과 원래 해석의 선택 기록을 분리해 확인한다.

use super::*;
use crate::project::{FieldQuery, RadiationObservable, recorded_fixture::open_copy};
use serde_json::json;
use std::fs;
use std::path::Path;

mod recorded;
mod transition;

/// @brief 네이티브 작업이 없는 경우에도 선언된 기록과 빈 값 및 잘못된 형식을 구별한다.
#[test]
fn recording_declaration_is_independent_of_raw_references()
{
    for key in ["field_recording", "radiation_recording"]
    {
        let mut manifest = json!({"artifacts":[]});
        assert_eq!(declared(&manifest, key).unwrap(), None);
        manifest[key] = Value::Null;
        assert_eq!(declared(&manifest, key).unwrap(), None);
        manifest[key] = json!({"frequency_hz":[2.4e9]});
        assert_eq!(declared(&manifest, key).unwrap(), Some(&manifest[key]));
        for invalid in [json!(false), json!(["오류"]), json!("기록")]
        {
            manifest[key] = invalid;
            assert!(matches!(declared(&manifest, key), Err(Error::Integrity(_))));
        }
    }
}

/// @brief 436 승인 사본의 하위 프로젝트를 임시 폴더로 복사하고 원본 폴더명을 유지한다.
fn approved(root: &Path, folder: &str, name: &str, digest: &str) -> Project
{
    fs::create_dir(root.join(folder)).unwrap();
    open_copy("TRACEWAVE_S30_EMPTY", root, &format!("{folder}/{name}"), digest)
}

/// @brief 과거 9점의 완료 해석과 현행 17점의 저장 조건이 함께 있는 승인 개정을 연다.
fn historical(root: &Path) -> Project
{
    approved(root, "과거 해석", "Rust", "051691d037db6df6a01cd20746ac976d467b993df25958030971a14735e57978")
}

/// @brief 현행 개정의 자료와 전체 완료 해석을 같은 페이지 조건으로 조회한다.
fn catalog(project: &Project, kind: &str) -> Value
{
    project.result_sources(&json!({"kind":kind, "offset":0, "limit":25})).unwrap()
}
