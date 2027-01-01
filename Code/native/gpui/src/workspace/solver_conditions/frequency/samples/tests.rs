//! @brief 주파수 표본의 저장 순서와 이전 선택 명령의 격리를 검증한다.

use super::{Command, Cursor, Source, Uuid};
use gpui::Keystroke;

/// @brief 명시한 키로 실제 표본 이동 명령을 만들고 현재 표에서 도착 번호를 읽는다.
fn moved(index: usize, total: usize, name: &str) -> Option<usize>
{
    let source = Source { condition: Uuid::nil(), cursor: Cursor::new(index), total };
    let key = Keystroke { key: name.to_owned(), ..Default::default() };
    let command = source.key(index, &key)?;
    source.destination(source.condition, source.cursor, total, command)
}

/// @brief 앞뒤 쪽과 마지막 한 줄을 오갈 때 순번을 하나씩 이어 간다.
#[test]
fn sample_keys_cross_pages_in_source_order()
{
    assert_eq!(moved(11, 25, "down"), Some(12));
    assert_eq!(moved(12, 25, "pagedown"), Some(24));
    assert_eq!(moved(24, 25, "pageup"), Some(12));
    assert_eq!(moved(12, 25, "up"), Some(11));
    assert_eq!(moved(11, 25, "home"), Some(0));
    assert_eq!(moved(0, 25, "end"), Some(24));
}

/// @brief 한 줄뿐인 표와 끝에서 멈추고 빈 표와 다른 단축키를 건너뛴다.
#[test]
fn sample_keys_respect_limits_and_modifiers()
{
    assert_eq!(moved(0, 0, "down"), None);
    assert_eq!(moved(0, 1, "up"), Some(0));
    assert_eq!(moved(0, 1, "pagedown"), Some(0));
    assert_eq!(moved(3, 4, "down"), Some(3));
    assert_eq!(moved(3, 4, "tab"), None);
    let source = Source { condition: Uuid::nil(), cursor: Cursor::new(3), total: 4 };
    let mut key = Keystroke { key: "up".to_owned(), ..Default::default() };
    key.modifiers.control = true;
    assert!(source.key(3, &key).is_none());
}

/// @brief 지연된 행과 쪽 명령은 같은 순번에 새로 들어온 표에도 적용하지 않는다.
#[test]
fn sample_actions_check_condition_and_original_cursor()
{
    let id = Uuid::new_v4();
    let cursor = Cursor::new(12);
    let source = Source { condition: id, cursor, total: 25 };
    assert_eq!(source.destination(id, cursor, 25, Command::Next), Some(24));
    assert_eq!(source.destination(id, cursor, 25, Command::Previous), Some(0));
    assert_eq!(source.destination(id, cursor, 25, Command::Row(25)), None);
    for command in [Command::Row(13), Command::Next, Command::Previous]
    {
        assert_eq!(source.destination(Uuid::new_v4(), cursor, 25, command), None);
        assert_eq!(source.destination(id, Cursor::new(12), 25, command), None);
        assert_eq!(source.destination(id, cursor, 26, command), None);
    }
}

/// @brief 조건 탭을 왕복한 뒤 번호와 총 표본 수가 같더라도 떠나기 전의 요청은 거절한다.
#[test]
fn reopening_the_frequency_tab_keeps_the_index_but_expires_the_table()
{
    let id = Uuid::new_v4();
    let cursor = Cursor::new(12);
    let source = Source { condition: id, cursor, total: 25 };
    let restored = cursor.renew();
    assert_eq!(restored.index, 12);
    assert_eq!(source.destination(id, restored, 25, Command::Row(13)), None);
    let current = Source { cursor: restored, ..source };
    assert_eq!(current.destination(id, restored, 25, Command::Row(13)), Some(13));
}
