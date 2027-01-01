//! @brief 설정 입력과 본창 단축키의 검색·문맥·충돌·복원 규칙을 대조한다.

use super::{Command, DesktopShortcuts, Keystroke, candidate, owner, search::{self, Scope}};

/// @brief 크게 표시해도 명령 이름과 사용 위치의 마지막 어절이 쪼개지지 않도록 줄바꿈 지점을 확인한다.
#[test]
fn enlarged_command_labels_wrap_between_phrases()
{
    use super::layout::phrase_pair;

    for (command, first, second) in [
        (Command::Cancel, "도구 또는", "입력 취소"),
        (Command::Tab, "다음 또는", "이전 항목"),
        (Command::Rename, "선택 객체", "이름 변경"),
        (Command::Save, "현재 작업의", "개정 저장"),
    ]
    {
        assert_eq!(phrase_pair(command.info().1), Some((first, second)));
    }
    assert_eq!(phrase_pair(Command::Cancel.context_label()), Some(("활성 도구", "또는 입력")));
    assert_eq!(phrase_pair(Command::Region.context_label()), Some(("본창 ·", "Shift로 역순")));
    assert_eq!(phrase_pair(Command::Rename.context_label()), None);
    assert_eq!(phrase_pair(Command::Palette.info().1), None);
}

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

/// @brief F2를 사용한 명령 찾기를 복원하면 빈 결과와 다른 명령이 남은 결과의 다음 조작을 구별한다.
#[test]
fn restore_changes_filtered_guidance_without_losing_the_stored_key()
{
    use super::layout::filtered_hint;

    let saved = user();
    let draft = Command::Palette.with_key(saved, 2);
    let restored = Command::Palette.with_key(draft, DesktopShortcuts::default().palette);
    let hint = |query: &str, keys: DesktopShortcuts|
    {
        let matches = |command| search::matches(command, Scope::All, query, keys, saved);
        let count = Command::ALL.into_iter().filter(|command| matches(*command)).count();
        filtered_hint(matches(Command::Palette), count)
    };
    assert_eq!(hint("명령 f2", draft), None);
    assert_eq!(hint("명령 f2", restored), Some("검색어나 적용 범위를 바꿔 다시 찾으세요."));
    assert_eq!(hint("영역간 Shift+F7", restored), Some("검색 결과에서 명령을 선택하세요."));
    assert_eq!(hint("명령 f8", restored), None);
    assert_eq!(hint("명령 Ctrl+Shift+P", restored), None);
}

/// @brief 설계 범위 밖에서 F2를 쓰는 명령을 먼저 복원해야 이름 변경의 기본 키가 비워진다.
#[test]
fn restore_rename_checks_the_hidden_palette_before_replacing_f4()
{
    use super::feedback::{Reference, Rejection, key_status};

    let saved = user();
    let draft = Command::Palette.with_key(saved, 2);
    let default = DesktopShortcuts::default();
    assert!(!search::matches(Command::Palette, Scope::Design, "", draft, saved));
    let taken = owner(Command::Rename, draft, default.rename).unwrap();
    assert_eq!(taken, Command::Palette);
    assert!(Command::Rename.with_key(draft, default.rename).validate().is_err());
    let conflict = Rejection::Occupied { command: Command::Rename, owner: taken, key: default.rename };
    let (message, _) = conflict.notice(draft);
    assert!(message.contains("F2 · 명령 찾기 사용 중"));
    assert!(message.contains("F4 유지"));
    let free = Command::Palette.with_key(draft, default.palette);
    let restored = Command::Rename.with_key(free, default.rename);
    assert!(restored.validate().is_ok());
    assert_eq!(restored, DesktopShortcuts { palette: 0, region: 7, rename: 2 });
    assert_eq!(key_status(Command::Rename, Reference::Stored(saved), restored, None), "미적용 · 기존 F4");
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

/// @brief 같은 문자열이라도 조합 시작·종료는 구분하고 커서만 이동할 때는 명령을 유지한다.
#[test]
fn query_tracks_composition_and_round_trips()
{
    let mut query = search::Query::default();
    assert!(!query.update("", false));
    assert!(query.update("이름", true));
    assert!(!query.update("이름", true));
    assert!(query.update("이름", false));
    assert!(!query.update("이름", false));
    assert!(query.update("F4", false));
    assert!(query.update("이름", false));
}

/// @brief F5를 제안한 뒤 중복 F7을 입력해도 기존 F4와 실제 적용될 키를 구별한다.
#[test]
fn rejected_key_keeps_the_pending_assignment_and_names_its_owner()
{
    use super::feedback::{Reference, Rejection, key_status};

    let draft = Command::Rename.with_key(user(), 5);
    let conflict = Rejection::Occupied { command: Command::Rename, owner: Command::Region, key: 7 };
    let (notice, detail) = conflict.notice(draft);
    for text in ["F7", "영역 간 이동", "F5 유지", "다른 키"]
    {
        assert!(notice.contains(text));
    }
    assert!(!notice.contains("E_CONFLICT"));
    assert!(detail.contains("E_CONFLICT"));
    let status = key_status(Command::Rename, Reference::Stored(user()), draft, Some(&conflict));
    assert!(status.contains("기존 F4"));
    assert!(status.contains("영역 간 이동 사용 중"));
    assert_eq!(key_status(Command::Rename, Reference::Stored(user()), draft, None), "미적용 · 기존 F4");
    assert_eq!(key_status(Command::Region, Reference::Stored(user()), draft, Some(&conflict)), "F7 유지");
    assert_eq!(key_status(Command::Palette, Reference::Stored(user()), draft, Some(&conflict)), "저장됨");
    assert_eq!(key_status(Command::Save, Reference::Stored(user()), draft, Some(&conflict)), "고정 키");
}

/// @brief 충돌 상대도 미적용 값이면 두 명령에서 모두 원래 키를 확인할 수 있다.
#[test]
fn changed_owner_keeps_its_previous_key_during_conflict()
{
    use super::feedback::{Reference, Rejection, key_status};

    let draft = Command::Region.with_key(user(), 9);
    let conflict = Rejection::Occupied { command: Command::Rename, owner: Command::Region, key: 9 };
    let status = key_status(Command::Region, Reference::Stored(user()), draft, Some(&conflict));
    assert!(status.contains("기존 F7"));
    assert!(status.contains("F9 유지"));
    assert_eq!(key_status(Command::Region, Reference::Stored(draft), draft, None), "저장됨");
}

/// @brief 원본을 읽을 수 없을 때 대체 표시한 값은 저장된 키로 안내하지 않는다.
#[test]
fn unavailable_settings_have_no_saved_binding()
{
    for command in Command::ALL
    {
        assert_eq!(super::feedback::key_status(command, super::feedback::Reference::ReadOnly, user(), None), "읽기 전용");
    }
}

/// @brief 줄여 쓴 사용 위치와 변경 전 설명 어느 쪽으로도 같은 명령을 찾는다.
#[test]
fn shortened_context_preserves_full_search_terms()
{
    for query in ["역순", "Shift로 역순", "이전 영역", "Shift+F7"]
    {
        assert!(search::matches(Command::Region, Scope::Studio, query, user(), user()));
        assert!(!search::matches(Command::Rename, Scope::All, query, user(), user()));
    }
}

/// @brief 외부 변경이 감지된 동안 초안을 되돌리거나 다른 키와 충돌해도 저장됨으로 표시하지 않는다.
#[test]
fn external_change_distinguishes_applied_keys_from_disk()
{
    use super::feedback::{Reference, Rejection, key_status};

    let applied = Reference::Applied(user());
    let draft = Command::Rename.with_key(user(), 5);
    let conflict = Rejection::Occupied { command: Command::Rename, owner: Command::Region, key: 7 };
    for command in [Command::Rename, Command::Region, Command::Palette]
    {
        assert_eq!(key_status(command, applied, user(), None), "현재 키");
    }
    assert_eq!(applied.summary(Command::Rename).as_deref(), Some("적용값 F4 · 기본값 F2"));
    assert_eq!(key_status(Command::Rename, applied, draft, None), "초안 · 현재 F4");
    let status = key_status(Command::Rename, applied, draft, Some(&conflict));
    assert!(status.contains("현재 F4"));
    assert!(status.contains("영역 간 이동 사용 중"));
    assert_eq!(key_status(Command::Save, applied, draft, None), "고정 키");
    assert!(Reference::ReadOnly.summary(Command::Rename).is_none());
    assert_eq!(Reference::Stored(draft).summary(Command::Rename).as_deref(), Some("저장값 F5 · 기본값 F2"));
}

/// @brief 충돌의 표시용 줄바꿈은 이전 저장값, 명령 이름과 검사 상태를 바꾸지 않는다.
#[test]
fn occupied_key_wraps_at_command_phrases()
{
    use super::layout::status_lines;

    for (original, visible) in [
        ("선택 객체 이름 변경 사용 중", "선택 객체\n이름 변경 사용 중"),
        ("미적용 · 기존 F8\n영역 간 이동 사용 중", "미적용 · 기존 F8\n영역 간 이동\n사용 중"),
        ("명령 찾기 사용 중", "명령 찾기\n사용 중"),
        ("미적용 · 기존 F8", "미적용 · 기존 F8"),
        ("고정 키", "고정 키"),
    ]
    {
        assert_eq!(status_lines(original), visible);
        assert_eq!(visible.replace('\n', " "), original.replace('\n', " "));
    }
}
