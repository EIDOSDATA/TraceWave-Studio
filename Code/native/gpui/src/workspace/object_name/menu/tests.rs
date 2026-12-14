//! @brief 메뉴 진입과 이동, 원본 ID 복사 문자열을 운영체제 클립보드와 분리해 검증한다.

use super::{Modifiers, Target, opens_menu, panel::destination};
use super::super::identity;
use uuid::Uuid;

/// @brief 실제 Windows 메뉴 키와 Shift+F10 외의 조합은 기존 명령으로 넘긴다.
#[test]
fn object_menu_reserves_only_context_keys()
{
    let none = Modifiers::default();
    let shift = Modifiers { shift: true, ..none };
    assert!(opens_menu("menu", none));
    assert!(opens_menu("f10", shift));
    assert!(!opens_menu("menu", shift));
    assert!(!opens_menu("f10", none));
    for modifiers in [
        Modifiers { control: true, ..shift }, Modifiers { alt: true, ..shift },
        Modifiers { platform: true, ..shift }, Modifiers { function: true, ..shift },
    ]
    {
        assert!(!opens_menu("f10", modifiers));
    }
    assert!(!opens_menu("f2", none));
}

/// @brief 미저장 시 이름 변경이 빠진 메뉴도 노출된 항목만 순환한다.
#[test]
fn object_menu_navigation_uses_visible_commands()
{
    for count in [2, 3]
    {
        assert_eq!(destination("up", false, 0, count), Some(count - 1));
        assert_eq!(destination("down", false, count - 1, count), Some(0));
        assert_eq!(destination("tab", true, 0, count), Some(count - 1));
        assert_eq!(destination("tab", false, count - 1, count), Some(0));
        assert_eq!(destination("home", false, 1, count), Some(0));
        assert_eq!(destination("end", false, 0, count), Some(count - 1));
        assert_eq!(destination("enter", false, 0, count), None);
    }
}

/// @brief 실제 검수 개정에서 원호와 다른 선의 ID를 한 번씩 대역에 전달하며 이름과 UUID를 섞지 않는다.
#[test]
fn object_menu_clipboard_uses_only_target_uuid()
{
    let arc = "1e77bf97-8129-4029-b20f-7519810a7e2c";
    let line = "18e60288-2409-4493-a270-d04789d64c95";
    let mut captured = Vec::new();
    for target in [
        Target::Tree(Uuid::parse_str(arc).unwrap()),
        Target::List("geometry", Uuid::parse_str(line).unwrap()),
    ]
    {
        let (kind, id) = target.key();
        assert_eq!(kind, "geometry");
        identity::copy(id, |item| captured.push(item.text().unwrap()));
    }
    assert_eq!(captured, [arc, line]);
}
