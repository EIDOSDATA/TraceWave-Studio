//! @brief 방사 기록 확인의 원문 보존, 표시 순서와 복귀 대상을 검증한다.

use super::{Comparison, Snapshot, Target, compare};

const OFF: Snapshot<'static> = Snapshot
{
    enabled: false,
    values: [""; 7],
};

const AUTO: Snapshot<'static> = Snapshot
{
    enabled: true,
    values: ["", "2e9", "", "", "10", "15", ""],
};

/// @brief 제목과 단위, 저장값, 새 입력을 한 행으로 만든다.
fn row(title: &str, before: &str, after: &str) -> Comparison
{
    (title.to_owned(), before.to_owned(), after.to_owned())
}

/// @brief 방사 기록을 켜면 쓰지 않던 항목과 선택 입력의 생략을 구별한다.
#[test]
fn recording_uses_visual_order_and_focuses_selected_option()
{
    let mut rows = Vec::new();
    assert_eq!(compare(OFF, AUTO, &mut rows), Some(Target::Recording(1)));
    assert_eq!(rows, [
        row("방사 기록", "기록 안 함", "기록"),
        row("주파수 1 (Hz)", "해당 없음", "2e9"),
        row("주파수 2 (Hz, 선택)", "해당 없음", "미지정"),
        row("주파수 3 (Hz, 선택)", "해당 없음", "미지정"),
        row("극각 θ 간격 (°)", "해당 없음", "10"),
        row("방위각 φ 간격 (°)", "해당 없음", "15"),
        row("기판과 폐곡면 사이 거리 (mm)", "해당 없음", "자동 배치"),
    ]);
    rows.clear();
    assert_eq!(compare(AUTO, OFF, &mut rows), Some(Target::Recording(0)));
    assert_eq!(rows[6], row("기판과 폐곡면 사이 거리 (mm)", "자동 배치", "해당 없음"));
}

/// @brief 기록을 다시 끄면 숨은 수치가 변경으로 남지 않고 이름은 그대로 비교한다.
#[test]
fn restoring_recording_ignores_unused_numbers_but_preserves_name()
{
    let mut current = Snapshot { enabled: false, ..AUTO };
    current.values[6] = "0";
    let mut rows = Vec::new();
    assert_eq!(compare(OFF, current, &mut rows), None);
    assert!(rows.is_empty());
    current.values[0] = " 새 이름 ";
    assert_eq!(compare(OFF, current, &mut rows), Some(Target::Input(0)));
    assert_eq!(rows, [row("새 조건 이름", "", " 새 이름 ")]);
    rows.clear();
    current.enabled = true;
    assert_eq!(compare(OFF, current, &mut rows), Some(Target::Input(0)));
    assert_eq!(rows.len(), 8);
    assert_eq!(rows[1], row("방사 기록", "기록 안 함", "기록"));
}

/// @brief 세 번째 값이 있으면 두 번째 칸을 생략으로 숨기지 않고 보완 대상으로 삼는다.
#[test]
fn missing_middle_frequency_is_not_a_trailing_omission()
{
    let mut current = AUTO;
    current.values[3] = "4e9";
    let mut rows = Vec::new();
    assert_eq!(compare(AUTO, current, &mut rows), Some(Target::Input(2)));
    assert_eq!(rows, [
        row("주파수 2 (Hz, 선택)", "미지정", ""),
        row("주파수 3 (Hz, 선택)", "미지정", "4e9"),
    ]);
    current.values[3] = "";
    rows.clear();
    assert_eq!(compare(AUTO, current, &mut rows), None);
    assert!(rows.is_empty());
}

/// @brief 수치가 같아도 원문이 바뀌면 별도 입력이며 0은 자동 배치가 아니다.
#[test]
fn numeric_format_and_zero_distance_survive_review()
{
    let mut current = AUTO;
    current.values[1] = "2000000000";
    current.values[4] = " 10 ";
    current.values[6] = "0";
    let mut rows = Vec::new();
    assert_eq!(compare(AUTO, current, &mut rows), Some(Target::Input(1)));
    assert_eq!(rows, [
        row("주파수 1 (Hz)", "2e9", "2000000000"),
        row("극각 θ 간격 (°)", "10", " 10 "),
        row("기판과 폐곡면 사이 거리 (mm)", "자동 배치", "0"),
    ]);
}

/// @brief 빈 값과 공백, 상태 문구를 붙여 넣은 잘못된 값에 같은 확인 결정을 쓸 수 없다.
#[test]
fn whitespace_and_literal_statuses_never_share_a_review()
{
    for (index, status) in [(2, "미지정"), (3, "미지정"), (6, "자동 배치")]
    {
        let mut initial = AUTO;
        if index == 3
        {
            initial.values[2] = "3e9";
        }
        let mut previous = Vec::new();
        for input in [" ", "  ", status, "해당 없음", "빈 입력", "입력 원문 「미지정」"]
        {
            let mut current = initial;
            current.values[index] = input;
            let mut rows = Vec::new();
            assert_eq!(compare(initial, current, &mut rows), Some(Target::Input(index)));
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].1, status);
            assert!(rows[0].2.contains(input));
            assert!(!previous.contains(&rows));
            previous.push(rows);
        }
    }
}
