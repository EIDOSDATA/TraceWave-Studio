//! @brief 설정 입력과 본창 단축키의 검색·문맥·충돌·복원 규칙을 대조한다.

use super::{Command, DesktopShortcuts, Keystroke, candidate, owner, search::{self, Scope}};

/// @brief 실제 키 이벤트의 키 이름과 보조 키를 사용한다.
fn stroke(key: &str, control: bool, shift: bool, alt: bool) -> Keystroke
{
    let mut stroke = Keystroke { key: key.to_owned(), ..Keystroke::default() };
    stroke.modifiers.control = control;
    stroke.modifiers.shift = shift;
    stroke.modifiers.alt = alt;
    stroke
}

fn user() -> DesktopShortcuts
{
    DesktopShortcuts { palette: 8, region: 7, rename: 4 }
}

/// @brief 이전 설정에서 지정한 F8·F7·F4가 명령과 검색에 동일하게 반영된다.
#[test]
fn stored_keys_match_the_commands_and_their_contexts()
{
    let keys = user();
    for (command, key, before) in [
        (Command::Palette, "f8", "ctrl+shift+p"),
        (Command::Region, "f7", "f6"),
        (Command::Rename, "f4", "f2"),
    ]
    {
        assert!(command.matches(keys, &stroke(key, false, false, false)));
        assert!(search::matches(command, Scope::All, key, keys, keys));
        assert!(!search::matches(command, Scope::All, before, keys, keys));
    }
    assert!(search::matches(Command::Region, Scope::Studio, "영역간 shift+F7", keys, keys));
    assert!(search::matches(Command::Rename, Scope::Design, "이름 f4", keys, keys));
    assert!(!search::matches(Command::Rename, Scope::Input, "이름 f4", keys, keys));
    assert!(search::matches(Command::Tab, Scope::Input, "shift+tab", keys, keys));
}

/// @brief 검색에 가려진 충돌도 확인하고 기본키가 타 명령에 쓰이면 복원할 수 없다.
#[test]
fn duplicate_or_occupied_default_preserves_the_entire_assignment()
{
    let keys = DesktopShortcuts { region: 2, ..user() };
    let reset = Command::Rename.number(DesktopShortcuts::default()).unwrap();
    assert_eq!(owner(Command::Rename, keys, reset), Some(Command::Region));
    assert!(Command::Rename.with_key(keys, reset).validate().is_err());
    assert_eq!(keys, DesktopShortcuts { palette: 8, region: 2, rename: 4 });
    assert_eq!(owner(Command::Rename, keys, 4), None);
    assert_eq!(owner(Command::Palette, keys, 4), Some(Command::Rename));
}

/// @brief 고정 키, 텍스트 입력과 조합 키를 재지정하지 않는다.
#[test]
fn capture_rejects_reserved_and_modified_strokes()
{
    for command in Command::ALL
    {
        for key in ["tab", "escape", "f1", "f10", "f02", "a", "enter"]
        {
            assert_eq!(candidate(command, &stroke(key, false, false, false)), None);
        }
        assert_eq!(candidate(command, &stroke("s", true, false, false)), None);
        assert_eq!(candidate(command, &stroke("f6", false, true, false)), None);
        assert_eq!(candidate(command, &stroke("f4", false, false, true)), None);
        for value in 2..=9
        {
            let key = stroke(&format!("f{value}"), false, false, false);
            assert_eq!(candidate(command, &key), command.number(user()).map(|_| value));
        }
    }
    assert!(Command::Region.matches(user(), &stroke("f7", false, true, false)));
    assert!(!Command::Rename.matches(user(), &stroke("f4", false, true, false)));
}

/// @brief 팔레트 기본 조합 복원 전후와 미적용 검색에서 남은 키가 서로 다름을 확인한다.
#[test]
fn restore_keeps_other_choices_and_searches_the_original_until_apply()
{
    let default = stroke("p", true, true, false);
    assert_eq!(candidate(Command::Palette, &default), Some(0));
    assert_eq!(candidate(Command::Region, &default), None);
    assert_eq!(candidate(Command::Palette, &stroke("p", true, true, true)), None);
    let next = Command::Palette.with_key(user(), 0);
    assert_eq!(next, DesktopShortcuts { palette: 0, ..user() });
    assert!(Command::Palette.matches(next, &default));
    assert!(!Command::Palette.matches(user(), &default));
    assert!(search::matches(Command::Palette, Scope::Studio, "f8", next, user()));
    assert!(search::matches(Command::Palette, Scope::Studio, "ctrl+shift+p", next, user()));
    assert!(!search::matches(Command::Palette, Scope::Studio, "f8", next, next));
}

/// @brief 허용된 전체 조합에서 개별 지정의 충돌 판정이 코어 검증과 일치해야 한다.
#[test]
fn all_valid_assignments_report_the_same_collision_as_core()
{
    let mut accepted = 0;
    for palette in [0, 2, 3, 4, 5, 6, 7, 8, 9]
    {
        for region in 2..=9
        {
            for rename in 2..=9
            {
                let current = DesktopShortcuts { palette, region, rename };
                if current.validate().is_err()
                {
                    continue;
                }
                accepted += 1;
                for command in [Command::Palette, Command::Region, Command::Rename]
                {
                    for candidate in 2..=9
                    {
                        let conflict = owner(command, current, candidate);
                        assert_eq!(conflict.is_some(), command.with_key(current, candidate).validate().is_err());
                    }
                }
            }
        }
    }
    assert_eq!(accepted, 392);
}
