//! @brief 명시 표본의 원래 순서와 편집 원문을 보존하며 제출할 값과 복귀 페이지를 구한다.

use super::EDIT_PAGE_ROWS;

/// @brief 오류 행의 전체 목록 번호를 해당 페이지의 첫 행 번호로 환산한다.
pub(super) fn page_start(index: usize) -> usize
{
    index / EDIT_PAGE_ROWS * EDIT_PAGE_ROWS
}

/// @brief 쪽 이동 후에는 같은 방향을 유지하고, 첫 쪽과 끝 쪽에서는 남은 단추를 선택한다.
pub(super) fn turn_page(offset: usize, count: usize, backwards: bool) -> Option<(usize, bool)>
{
    let last = page_start(count.saturating_sub(1));
    let next = if backwards { offset.saturating_sub(EDIT_PAGE_ROWS) } else { offset.saturating_add(EDIT_PAGE_ROWS) };
    if next == offset || next > last || offset > last
    {
        return None;
    }
    let use_previous = next == last || (backwards && next > 0);
    Some((next, use_previous))
}

/// @brief 선택한 행의 최신 입력을 포함하고 제출본에서만 각 행 양끝의 공백을 제거한다.
pub(super) fn submitted_lines<'a>(lines: &'a [String], current: Option<(usize, &'a str)>) -> Vec<&'a str>
{
    lines.iter().enumerate().map(|(index, line)|
    {
        let value = match current
        {
            Some((selected, value)) if selected == index => value,
            _ => line.as_str(),
        };
        value.trim()
    }).collect()
}

#[cfg(test)]
mod tests
{
    use super::{page_start, submitted_lines, turn_page};

    /// @brief 40개 표본의 중간 쪽과 마지막 쪽에 한 행만 남은 경우에도 초점을 잃지 않는다.
    #[test]
    fn page_turn_keeps_focus_on_a_visible_direction()
    {
        assert_eq!(turn_page(0, 40, false), Some((8, false)));
        assert_eq!(turn_page(16, 40, true), Some((8, true)));
        assert_eq!(turn_page(8, 40, true), Some((0, false)));
        assert_eq!(turn_page(24, 40, false), Some((32, true)));
        assert_eq!(turn_page(0, 9, false), Some((8, true)));
        assert_eq!(turn_page(8, 9, true), Some((0, false)));
        assert_eq!(turn_page(0, 0, false), None);
        assert_eq!(turn_page(0, 8, true), None);
        assert_eq!(turn_page(8, 9, false), None);
    }

    /// @brief 페이지 경계 앞뒤의 표본을 열 때 원래 행이 속한 페이지를 선택한다.
    #[test]
    fn diagnostic_page_uses_the_absolute_row()
    {
        assert_eq!(page_start(0), 0);
        assert_eq!(page_start(7), 0);
        assert_eq!(page_start(8), 8);
        assert_eq!(page_start(17), 16);
    }

    /// @brief 빈 행과 잘못된 단위를 숨기지 않고 앞뒤 공백을 편집 원문에 유지한다.
    #[test]
    fn submission_preserves_the_draft_and_row_order()
    {
        let lines = ["  2400 MHz  ", "  ", "  2450 MHz "].map(str::to_owned);
        let current = "  2.5 단위 오류  ";
        let values = submitted_lines(&lines, Some((2, current)));
        assert_eq!(values, ["2400 MHz", "", "2.5 단위 오류"]);
        assert_eq!(submitted_lines(&lines, None), ["2400 MHz", "", "2450 MHz"]);
        assert_eq!(lines[0], "  2400 MHz  ");
        assert_eq!(lines[2], "  2450 MHz ");
    }
}
