//! @brief 표시한 영역의 표본 번호와 원본 단면의 표본 번호를 구분한다.

use super::super::samples::Region;

/// @brief 시작 번호가 1인 입력을 현재 영역에서 가로 방향으로 먼저 세는 마커 인덱스로 바꾼다.
/// @param text 사용자가 조합을 마친 표본 번호다.
/// @param region 현재 그림에 적용된 표본 범위다.
/// @return 첫 표본을 0으로 센 위치 또는 수정할 수 있는 번호 범위다.
pub(super) fn parse_number(text: &str, region: Region) -> Result<usize, String>
{
    let Some(count) = region.u_count.checked_mul(region.v_count).filter(|count| *count > 0) else
    {
        return Err("표본 범위를 다시 조회한 뒤 번호를 입력하세요.".to_owned());
    };
    let digits = text.trim();
    if digits.bytes().all(|byte| byte.is_ascii_digit())
        && let Ok(number) = digits.parse::<usize>()
        && (1..=count).contains(&number)
    {
        return Ok(number - 1);
    }
    if count == 1
    {
        return Err("이 영역에는 1번 표본만 있습니다.".to_owned());
    }
    Err(format!("표시 번호는 1부터 {count}까지의 정수입니다."))
}

/// @brief 관심 영역의 행과 열에 원래 시작 위치를 더한 뒤 전체 단면의 가로 표본 수로 번호를 계산한다.
/// @param region 두 축의 첫 위치와 표시 개수다.
/// @param dimensions 원문 단면 전체의 가로와 세로 표본 수다.
/// @param marker 첫 표본을 0으로 센 표시 영역의 마커 인덱스다.
/// @return 전체 단면의 첫 표본을 1로 센 번호다. 좌표나 전체 표본 수가 유효하지 않으면 번호를 생략한다.
pub(super) fn source_number(region: Region, dimensions: [usize; 2], marker: usize) -> Option<usize>
{
    let [width, height] = dimensions;
    width.checked_mul(height)?;
    if !region.fits(width, height) || marker >= region.u_count * region.v_count
    {
        return None;
    }
    let column = region.u_start + marker % region.u_count;
    let row = region.v_start + marker / region.u_count;
    Some(row * width + column + 1)
}

#[cfg(test)]
mod tests
{
    use super::{Region, parse_number, source_number};

    /// @brief 두 조회 페이지의 경계까지 포함해 원본 한 행의 너비가 표시 영역보다 큰 경우를 확인한다.
    #[test]
    fn cropped_rows_recover_original_numbers()
    {
        let region = Region { u_start: 20, u_count: 43, v_start: 0, v_count: 24 };
        for (input, original) in [("1", 21), ("43", 63), ("44", 84), ("989", 1449), ("990", 1470),
            (" 1001 ", 1481), ("1032", 1512)]
        {
            let marker = parse_number(input, region).unwrap();
            assert_eq!(source_number(region, [63, 24], marker), Some(original));
        }
        assert_eq!(source_number(region, [63, 24], 1032), None);
    }

    /// @brief 두 축의 시작 위치가 모두 달라진 영역과 한 점만 선택한 영역을 대조한다.
    #[test]
    fn both_offsets_survive_single_sample_selection()
    {
        let region = Region { u_start: 3, u_count: 3, v_start: 4, v_count: 3 };
        assert_eq!(source_number(region, [7, 8], 0), Some(32));
        assert_eq!(source_number(region, [7, 8], 8), Some(48));
        let point = Region { u_start: 5, u_count: 1, v_start: 6, v_count: 1 };
        assert_eq!(source_number(point, [7, 8], 0), Some(48));
        assert!(parse_number("2", point).is_err());
    }

    /// @brief 다른 영역의 번호, 부호, 소수, 잘못 붙여넣은 문자열에는 현재 허용 범위를 안내한다.
    #[test]
    fn invalid_numbers_report_displayed_limit()
    {
        let region = Region::full(43, 24);
        for text in ["", "  ", "0", "-1", "+1", "2.5", "1,001", "1e3", "한", "1033", "18446744073709551616"]
        {
            assert!(parse_number(text, region).unwrap_err().contains("1부터 1032까지"));
        }
    }

    /// @brief 원문이나 관심 영역의 축이 비었거나 끝점과 표본 수 계산이 넘치는 경우를 거부한다.
    #[test]
    fn invalid_dimensions_do_not_wrap()
    {
        for region in [Region::full(0, 1), Region::full(1, 0), Region::full(usize::MAX, 2)]
        {
            assert!(parse_number("1", region).is_err());
            assert_eq!(source_number(region, [7, 8], 0), None);
        }
        let point = Region::full(1, 1);
        assert_eq!(source_number(point, [usize::MAX, 2], 0), None);
        assert_eq!(source_number(Region { u_start: usize::MAX, ..point }, [usize::MAX, 1], 0), None);
        assert_eq!(source_number(Region { v_start: 8, ..point }, [7, 8], 0), None);
        assert_eq!(source_number(Region::full(usize::MAX, 1), [usize::MAX, 1], usize::MAX - 1), Some(usize::MAX));
    }
}
