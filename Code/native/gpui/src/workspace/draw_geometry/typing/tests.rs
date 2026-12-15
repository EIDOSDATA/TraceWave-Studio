//! @brief 도면에서 숫자 입력을 시작할 때 키보드 배열과 기존 좌표 원문을 보존하는지 확인한다.

use super::{append_coordinate, coordinate_key};
use gpui::{KeyDownEvent, Keystroke, Modifiers};

/// @brief 물리 키 이름과 실제 입력 문자를 독립적으로 지정한다.
fn press(key: &str, text: Option<&str>) -> KeyDownEvent
{
    KeyDownEvent {
        keystroke: Keystroke {
            key: key.to_owned(), key_char: text.map(str::to_owned), modifiers: Modifiers::default(),
        },
        is_held: false,
        prefer_character_input: false,
    }
}

/// @brief 숫자판과 Shift로 입력하는 더하기 기호를 인식하고 다른 문자를 숫자로 오인하지 않는다.
#[test]
fn starts_with_actual_digit_sign_or_decimal_point()
{
    for key in ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "-", "+", "."]
    {
        assert_eq!(coordinate_key(&press(key, None)), key.chars().next());
    }
    assert_eq!(coordinate_key(&press("numpad2", Some("2"))), Some('2'));
    let mut shifted = press("=", Some("+"));
    shifted.keystroke.modifiers.shift = true;
    assert_eq!(coordinate_key(&shifted), Some('+'));
    shifted.keystroke = press("1", Some("!")).keystroke;
    shifted.keystroke.modifiers.shift = true;
    assert_eq!(coordinate_key(&shifted), None);
    shifted.keystroke.key_char = None;
    assert_eq!(coordinate_key(&shifted), None);
}

/// @brief 방향키, 후보 전환과 다른 명령, 조합·반복 입력은 좌표 명령으로 처리하지 않는다.
#[test]
fn leaves_navigation_shortcuts_and_composition_alone()
{
    for key in ["space", "escape", "home", "left", "tab", "f2", "enter", "한", "12", ""]
    {
        assert_eq!(coordinate_key(&press(key, None)), None);
    }
    let event = press("1", Some("1"));
    for modifiers in [
        Modifiers { control: true, ..Default::default() },
        Modifiers { alt: true, ..Default::default() },
        Modifiers { platform: true, ..Default::default() },
        Modifiers { function: true, ..Default::default() },
    ]
    {
        let mut shortcut = event.clone();
        shortcut.keystroke.modifiers = modifiers;
        assert_eq!(coordinate_key(&shortcut), None);
    }
    assert_eq!(coordinate_key(&KeyDownEvent { is_held: true, ..event.clone() }), None);
    assert_eq!(coordinate_key(&KeyDownEvent { prefer_character_input: true, ..event }), None);
}

/// @brief 표시 단위 환산은 점 지정까지 미루고 첫 글자와 미완성 지수, 소수 자릿수를 보존한다.
#[test]
fn appends_once_without_converting_or_replacing_existing_draft()
{
    for (before, key, expected) in [("", '-', "-"), ("18", '2', "182"), ("0.0", '2', "0.02"), ("1e", '-', "1e-")]
    {
        assert_eq!(append_coordinate(Some(before), key).as_deref(), Some(expected));
    }
    assert!(append_coordinate(None, '7').is_none());
}
