//! @brief 승인 명령 순서, 한글·별칭 검색과 실제로 적용한 단축키를 확인한다.

use super::{Command, ITEMS, matches, next_index};
use crate::preferences::ShortcutCommand;
use gpui::{Keystroke, Modifiers};
use tracewave_core::DesktopShortcuts;

/// @brief 원호의 네 명령은 한글과 영역을 섞어 검색해도 같은 명령을 가리킨다.
#[test]
fn matches_hangul_and_aliases()
{
    let keys = DesktopShortcuts::default();
    let arc = matches("원호", keys);
    let commands = arc.iter().map(|row| row.command).collect::<Vec<_>>();
    assert_eq!(commands, [Command::Arc, Command::Endpoints, Command::Rename, Command::Review]);
    assert_eq!(matches("arc 설계", keys)[0].command, Command::Arc);
    assert_eq!(matches("원호 이름", keys)[0].command, Command::Rename);
    assert_eq!(matches("원호 해석", keys)[0].command, Command::Review);
    assert_eq!(matches("OCCT 진단", keys)[0].command, Command::Environment);
    assert!(matches("검수 일치 없음", keys).is_empty());
}

/// @brief 띄어쓰기와 하이픈이 달라도 기본 적층의 한 가지 진입점만 반환한다.
#[test]
fn stack_search_keeps_the_original_editor()
{
    for query in ["stackup 두께", "설계 STACK-UP", "기본적층", "스택업", "명목 총두께", "기판두께", "적층단면"]
    {
        let choices = matches(query, DesktopShortcuts::default());
        assert_eq!(choices.len(), 1, "{query}");
        assert_eq!(choices[0].command, Command::Stack);
        assert_eq!(choices[0].id, "command-stack");
    }
}

/// @brief 사용자가 가진 원래 식별자의 종류와 관계없이 같은 읽기 전용 명령을 찾는다.
#[test]
fn request_search_has_one_read_only_target()
{
    for query in [
        "영수증", "명령 조회", "작업 접수", "발행 확인", "취소 응답", "후보 채택", "측정 첨부", "첨부 조회",
        "격자 연구", "연구 조회", "적응 연구", "스윕 접수", "PCB 전송", "기판 전송", "조각 접수",
        "RF 검증", "검증 캠페인", "캠페인 취소", "RF 판정", "판정 보고서", "요청 키", "request_key", "Receipt",
    ]
    {
        let choices = matches(query, DesktopShortcuts::default());
        assert_eq!(choices.len(), 1, "{query}");
        assert_eq!(choices[0].command, Command::Receipts);
        assert_eq!(choices[0].id, "command-receipts");
    }
}

/// @brief 검색 결과가 없거나 경계에 도달해도 이전 행을 잘못 실행하지 않는다.
#[test]
fn arrows_keep_the_selected_row_inside_the_filtered_list()
{
    assert_eq!(next_index(0, 0, "down"), None);
    assert_eq!(next_index(0, 4, "up"), Some(0));
    assert_eq!(next_index(3, 4, "down"), Some(3));
    assert_eq!(next_index(1, 4, "end"), Some(3));
    assert_eq!(next_index(2, 4, "home"), Some(0));
    assert_eq!(next_index(2, 4, "left"), None);
    assert_eq!(matches(" ", DesktopShortcuts::default()).len(), ITEMS.len());
    assert!(matches("---", DesktopShortcuts::default()).is_empty());
}

/// @brief 재지정한 명령 찾기 및 이름 변경 키만 현재 문맥에 반영한다.
#[test]
fn accepts_default_or_reassigned_shortcuts_without_a_duplicate()
{
    let default = DesktopShortcuts::default();
    let changed = DesktopShortcuts { palette: 8, rename: 4, ..default };
    let key = Keystroke
    {
        key: "p".to_owned(),
        modifiers: Modifiers { control: true, shift: true, ..Default::default() },
        ..Default::default()
    };
    let f8 = Keystroke { key: "f8".to_owned(), ..Default::default() };
    assert!(ShortcutCommand::Palette.matches(default, &key));
    assert!(!ShortcutCommand::Palette.matches(changed, &key));
    assert!(ShortcutCommand::Palette.matches(changed, &f8));
    assert!(!ShortcutCommand::Palette.matches(default, &f8));
    assert!(matches("f2", changed).is_empty());
    assert_eq!(matches("이름 F4", changed)[0].command, Command::Rename);
}
