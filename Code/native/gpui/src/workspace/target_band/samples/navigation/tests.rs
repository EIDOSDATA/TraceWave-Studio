//! @brief 명시 표본의 행 이동과 페이지 경계에서 사용하는 목록 번호를 검증한다.

use super::{EDIT_PAGE_ROWS, Keystroke, destination};

/// @brief 입력란에서 누른 키 이름을 실제 이동 계산에 전달한다.
fn key(name: &str) -> Keystroke
{
    Keystroke
    {
        key: name.to_owned(),
        ..Keystroke::default()
    }
}

/// @brief 페이지의 마지막 값에서 다음 쪽 첫 값으로 이동한 뒤 같은 번호로 복귀한다.
#[test]
fn adjacent_rows_cross_the_page_boundary()
{
    let size = EDIT_PAGE_ROWS;
    assert_eq!(destination(&key("down"), size - 1, 40), Some(size));
    assert_eq!(destination(&key("up"), size, 40), Some(size - 1));
    assert_eq!(destination(&key("pagedown"), size, 40), Some(size * 2));
    assert_eq!(destination(&key("pageup"), size * 2, 40), Some(size));
}

/// @brief 마지막 페이지가 짧아도 유효한 행에 멈추고 되감지 않는다.
#[test]
fn incomplete_pages_stop_at_the_last_sample()
{
    assert_eq!(destination(&key("pagedown"), 7, 12), Some(11));
    assert_eq!(destination(&key("pageup"), 11, 12), Some(3));
    assert_eq!(destination(&key("pageup"), 3, 12), Some(0));
    assert_eq!(destination(&key("up"), 0, 12), Some(0));
    assert_eq!(destination(&key("down"), 11, 12), Some(11));
    assert_eq!(destination(&key("pagedown"), 1000, 1001), Some(1000));
}

/// @brief 빈 목록과 사라진 행은 건너뛰고 한 행뿐이면 위치를 바꾸지 않는다.
#[test]
fn missing_and_single_rows_do_not_move()
{
    for name in ["up", "down", "pageup", "pagedown"]
    {
        let stroke = key(name);
        assert_eq!(destination(&stroke, 0, 0), None);
        assert_eq!(destination(&stroke, 1, 1), None);
        assert_eq!(destination(&stroke, 0, 1), Some(0));
    }
}

/// @brief 선택과 입력을 위한 키, 보조 키 조합은 행 이동에서 제외한다.
#[test]
fn text_editing_and_modified_keys_pass_through()
{
    for name in ["left", "right", "home", "end", "tab", "enter", "delete", "escape"]
    {
        assert_eq!(destination(&key(name), 4, 40), None);
    }
    let mut arrow = key("down");
    arrow.modifiers.shift = true;
    assert_eq!(destination(&arrow, 4, 40), None);
    let mut page = key("pageup");
    page.modifiers.control = true;
    assert_eq!(destination(&page, 9, 40), None);
}
