//! @brief 검토표의 열 수와 실제 표본 수가 바뀌는 경계를 확인한다.

use super::*;

/// @brief 한 포트, 가변 기준과 전달 채널의 끝 열이 달라도 첫 열로 돌아올 수 있다.
#[test]
fn first_and_last_columns()
{
    for count in [6, 7, 8]
    {
        let start = Position::default();
        let end = start.step("end", 1, count).unwrap();
        assert_eq!(end.column, count - 1);
        assert_eq!(end.step("right", 1, count), Some(end));
        assert_eq!(end.step("home", 1, count), Some(start));
        assert_eq!(start.step("left", 1, count), Some(start));
    }
}

/// @brief 네 행씩 읽는 표에서 마지막 한 행까지 같은 열로 왕복한다.
#[test]
fn sample_pages_preserve_column()
{
    let mut reader = Reader::default();
    reader.position.column = 2;
    for (row, key) in (0..101).map(|row| (row, "down")).chain((0..101).rev().map(|row| (row, "up")))
    {
        assert_eq!(reader.position, Position { row, column: 2 });
        assert_eq!(reader.page(), row / 4 * 4);
        reader.position = reader.position.step(key, 101, 6).unwrap();
    }
}

/// @brief 빈 자료나 표에 할당하지 않은 키는 이동시키지 않는다.
#[test]
fn absent_values_do_not_create_positions()
{
    let cell = Position::default();
    assert_eq!(cell.step("down", 0, 6), None);
    assert_eq!(cell.step("end", 1, 0), None);
    assert_eq!(cell.step("tab", 1, 6), None);
}

/// @brief 입력 기준 열이 사라져도 같은 주파수의 출력 기준 열에 머문다.
#[test]
fn changing_reference_columns_preserves_sample()
{
    let mut reader = Reader::default();
    reader.position = Position { row: 100, column: 7 };
    reader.set_reference_count(1);
    assert_eq!(reader.position, Position { row: 100, column: 6 });
    reader.set_reference_count(2);
    assert_eq!(reader.position, Position { row: 100, column: 6 });
    reader.select_row(96);
    assert_eq!(reader.position, Position { row: 96, column: 6 });
}
