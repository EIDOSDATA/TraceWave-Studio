//! @brief 명시 표본의 원래 순서와 편집 원문을 보존하며 제출할 값과 복귀 페이지를 구한다.

use super::EDIT_PAGE_ROWS;

/// @brief 오류 행의 전체 목록 번호를 해당 페이지의 첫 행 번호로 환산한다.
pub(super) fn page_start(index: usize) -> usize
{
    index / EDIT_PAGE_ROWS * EDIT_PAGE_ROWS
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
    use super::{page_start, submitted_lines};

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
