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

/// @brief 저장할 수 없는 이름은 경로처럼 보이지 않고 수정할 조건을 알려야 한다.
#[test]
fn preview_tracks_the_desktop_folder_contract()
{
    let parent = Path::new("대상 위치");
    for (leaf, hint) in [
        ("LPT².txt", "예약"), ("CON.txt", "예약"), ("회로.", "끝"), ("회로 ", "끝"),
        ("가?나", "문자"), ("a*b", "문자"), ("a\tb", "문자"), ("..", "경로"), ("a/b", "경로"),
    ]
    {
        let message = preview(Some(parent), Some("이름"), Some(leaf));
        assert!(!message.starts_with("생성할 폴더") && message.contains(hint), "{leaf:?} {message}");
    }
    let name = "이".repeat(256);
    assert!(preview(Some(parent), Some(&name), Some("")).contains("255"));
    assert!(preview(Some(parent), Some(&name), Some("별도 폴더")).ends_with("별도 폴더"));
    let normal = "이".repeat(255);
    assert!(preview(Some(parent), Some(&normal), Some("")).ends_with(&normal));
}

/// @brief 올바른 이름으로 바꾸기 전까지 단순 이동이나 조합은 오류를 지우지 않는다.
#[test]
fn only_a_relevant_committed_edit_releases_the_alert()
{
    use super::Rejected;
    let name = Rejected::Name(" ".to_owned());
    assert!(!name.changed(None, Some("폴더")));
    assert!(!name.changed(Some(" "), Some("다른 폴더")));
    assert!(name.changed(Some("회로"), Some("폴더")));
    let folder = Rejected::Folder("기존 사본".to_owned());
    assert!(!folder.changed(Some("다른 이름"), Some("기존 사본")));
    assert!(!folder.changed(Some("기존 사본"), Some("")));
    assert!(!folder.changed(Some("설계"), None));
    assert!(folder.changed(Some("기존 사본"), Some("신규 폴더")));
    assert!(folder.changed(Some("표시 이름 변경"), Some("")));
    assert!(!Rejected::Composing.changed(None, Some("")));
    assert!(Rejected::Composing.changed(Some("이름"), Some("")));
}

/// @brief 길이 표시만 바꾸는 단위 묶음에서 보조 키와 일반 Tab은 처리하지 않는다.
#[test]
fn unit_arrows_move_and_wrap_in_both_directions()
{
    use super::NewProject;
    let adjacent = |index, key: &str|
    {
        NewProject::adjacent_unit(index, &gpui::Keystroke { key: key.to_owned(), ..Default::default() })
    };
    for index in 0..3
    {
        for key in ["left", "up"]
        {
            assert_eq!(adjacent(index, key), Some((index + 2) % 3));
        }
        for key in ["right", "down"]
        {
            assert_eq!(adjacent(index, key), Some((index + 1) % 3));
        }
        assert_eq!(adjacent(index, "tab"), None);
        let mut stroke = gpui::Keystroke { key: "right".to_owned(), ..Default::default() };
        stroke.modifiers.control = true;
        assert_eq!(NewProject::adjacent_unit(index, &stroke), None);
    }
}
