//! @brief 자동 폴더 이름과 직접 입력을 구분하고 입력 조합 중에는 결과 경로를 만들지 않는다.

use super::location::{folder_name, preview};
use std::path::Path;

/// @brief 폴더 입력 문제만 해결 동작을 덧붙이고 다른 오류 원문은 보존한다.
#[test]
fn creation_error_only_explains_known_folder_failures()
{
    use super::location::creation_error;
    use tracewave_core::Error;
    let conflict = Error::Conflict("기존 프로젝트 경로를 덮어쓸 수 없습니다.");
    let schema = Error::Schema("새 프로젝트 폴더 이름을 확인하십시오.");
    assert!(creation_error(&conflict).contains("다른 폴더 이름"));
    assert!(creation_error(&schema).ends_with("(E_SCHEMA)"));
    let other = Error::Conflict("프로젝트 개정 충돌");
    assert_eq!(creation_error(&other), other.to_string());
}

#[test]
fn manual_folder_keeps_the_original_name_and_spaces()
{
    assert_eq!(folder_name("한글 이름", ""), "한글 이름");
    assert_eq!(folder_name("회로: 표시 이름", "회로 설계"), "회로 설계");
    assert_eq!(folder_name("회로", " 입력값 "), " 입력값 ");
}

#[test]
fn preview_does_not_show_a_path_outside_the_parent()
{
    let parent = Path::new("대상 위치");
    for folder in [".", "..", "../설계", "가\\나", "C:프로젝트"]
    {
        assert!(!preview(Some(parent), Some("표시"), Some(folder)).starts_with("생성할 폴더"));
    }
    assert!(preview(Some(parent), None, Some("설계")).contains("조합"));
    assert!(preview(Some(parent), Some("회로: 새 설계"), Some("별도 위치")).ends_with("별도 위치"));
}
