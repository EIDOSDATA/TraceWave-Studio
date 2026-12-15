//! @brief 성능 기준 선택의 순환과 보조 키, 저장한 방식의 복귀 위치를 확인한다.

use super::{Keystroke, Mode};

/// @brief 방향키 이름을 실제 선택 계산에 전달한다.
fn stroke(name: &str) -> Keystroke
{
    Keystroke
    {
        key: name.to_owned(),
        ..Keystroke::default()
    }
}

/// @brief 각 방식의 저장 키와 단추 순번이 일치한다.
#[test]
fn saved_modes_restore_the_same_tab_position()
{
    for (position, mode) in Mode::ORDER.into_iter().enumerate()
    {
        assert_eq!(mode.index(), position);
        assert_eq!(Mode::load(mode.key()), mode);
    }
}

/// @brief 방향키 한 번은 한 단계만 이동하고 반대 방향으로 누르면 원래 선택으로 복귀한다.
#[test]
fn arrows_cycle_within_one_metric()
{
    for (forward, backward) in [("right", "left"), ("down", "up")]
    {
        let mut current = Mode::Absent;
        for next in [Mode::Missing, Mode::Value, Mode::Absent]
        {
            assert_eq!(current.adjacent(&stroke(forward)), Some(next));
            assert_eq!(next.adjacent(&stroke(backward)), Some(current));
            current = next;
        }
    }
}

/// @brief 기존 명령과 입력 이동에 쓰이는 키는 표준 처리 경로에 남긴다.
#[test]
fn shortcuts_and_text_keys_pass_through()
{
    for name in ["tab", "enter", "space", "escape", "home", "end", "f2"]
    {
        assert_eq!(Mode::Value.adjacent(&stroke(name)), None);
    }
    let mut key = stroke("right");
    key.modifiers.shift = true;
    assert_eq!(Mode::Missing.adjacent(&key), None);
    key.modifiers.shift = false;
    key.modifiers.control = true;
    assert_eq!(Mode::Absent.adjacent(&key), None);
}
