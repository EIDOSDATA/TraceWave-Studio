//! @brief 화면을 열지 않고도 필드 기록의 유효 입력과 초점 순서를 검증한다.

use super::{Comparison, Region, Snapshot, Target, compare_fields};

const VOLUME: Snapshot<'static> = Snapshot
{
    region: Region::Volume,
    magnetic: None,
    values: ["", "1e9", "0", "10", "-2", "8", "0", "2"],
};

/// @brief 비교 화면의 행 제목과 두 원문을 순서대로 검증한다.
fn row(title: &str, before: &str, after: &str) -> Comparison
{
    (title.to_owned(), before.to_owned(), after.to_owned())
}

/// @brief 체적 기록을 켰다가 원래 상태로 돌아오면 숨은 숫자와 자기장 변경을 제외한다.
#[test]
fn field_restored_region_ignores_inactive_values()
{
    let initial = Snapshot { region: Region::Unset, values: [""; 8], ..VOLUME };
    let edited = Snapshot { region: Region::Unset, magnetic: Some(true), ..VOLUME };
    let mut rows = Vec::new();
    assert_eq!(compare_fields(initial, edited, &mut rows), None);
    for axis in 0..3
    {
        let plane = Snapshot { region: Region::Plane(axis), ..VOLUME };
        let mut current = plane;
        current.values[3 + 2 * axis] = "숨은 끝 좌표";
        assert_eq!(compare_fields(plane, current, &mut rows), None);
    }
    assert!(rows.is_empty());
}

/// @brief 단면 기록을 켜면 미사용, 빈 수치, 영점과 미정이 구별되고 영역 버튼이 먼저 선택된다.
#[test]
fn field_plane_review_includes_only_active_coordinates_in_order()
{
    let initial = Snapshot { region: Region::Unset, ..VOLUME };
    let mut plane = Snapshot { region: Region::Plane(2), ..VOLUME };
    plane.values[1] = "";
    let mut rows = Vec::new();
    assert_eq!(compare_fields(initial, plane, &mut rows), Some(Target::Area(3)));
    assert_eq!(rows, [
        row("기록 영역", "기록 안 함", "Z 단면"),
        row("기록 주파수 (Hz)", "해당 없음", ""),
        row("X 시작 (mm)", "해당 없음", "0"),
        row("X 끝 (mm)", "해당 없음", "10"),
        row("Y 시작 (mm)", "해당 없음", "-2"),
        row("Y 끝 (mm)", "해당 없음", "8"),
        row("Z 단면 좌표 (mm)", "해당 없음", "0"),
        row("자기장 H", "해당 없음", "미정"),
    ]);
    rows.clear();
    assert_eq!(compare_fields(plane, initial, &mut rows), Some(Target::Area(0)));
    assert_eq!(rows.len(), 8);
    assert_eq!(rows[6], row("Z 단면 좌표 (mm)", "0", "해당 없음"));
    assert_eq!(rows[7], row("자기장 H", "미정", "해당 없음"));
}

/// @brief 이름 변경이 영역 전환보다 먼저이며 단면과 체적 사이에는 법선축 끝 좌표만 달라진다.
#[test]
fn field_name_precedes_region_and_only_changed_endpoints_are_listed()
{
    let mut plane = Snapshot { region: Region::Plane(0), ..VOLUME };
    plane.values[0] = " 새 단면 ";
    let mut rows = Vec::new();
    assert_eq!(compare_fields(VOLUME, plane, &mut rows), Some(Target::Input(0)));
    assert_eq!(rows, [
        row("새 조건 이름", "", " 새 단면 "),
        row("기록 영역", "체적", "X 단면"),
        row("X 끝 (mm)", "10", "해당 없음"),
    ]);
    let other = Snapshot { region: Region::Plane(1), ..plane };
    rows.clear();
    assert_eq!(compare_fields(plane, other, &mut rows), Some(Target::Area(2)));
    assert_eq!(rows, [
        row("기록 영역", "X 단면", "Y 단면"),
        row("X 끝 (mm)", "해당 없음", "10"),
        row("Y 끝 (mm)", "8", "해당 없음"),
    ]);
}

/// @brief 수치로 같아도 입력 원문이 다르면 변경으로 남기며 잘못된 입력도 버리지 않는다.
#[test]
fn field_numbers_keep_format_units_and_empty_inputs()
{
    let mut current = VOLUME;
    current.values[1] = "1000000000";
    current.values[2] = "0.00";
    current.values[5] = "";
    current.values[7] = " 아직 ";
    let mut rows = Vec::new();
    assert_eq!(compare_fields(VOLUME, current, &mut rows), Some(Target::Input(1)));
    assert_eq!(rows, [
        row("기록 주파수 (Hz)", "1e9", "1000000000"),
        row("X 시작 (mm)", "0", "0.00"),
        row("Y 끝 (mm)", "8", ""),
        row("Z 끝 (mm)", "2", " 아직 "),
    ]);
}

/// @brief 자기장만 바꾸면 미정과 기록 여부를 구분하고 현재 선택 버튼으로 복귀한다.
#[test]
fn field_magnetic_review_targets_each_selected_button()
{
    let off = Snapshot { magnetic: Some(false), ..VOLUME };
    let on = Snapshot { magnetic: Some(true), ..VOLUME };
    for (before, after, button, old, new) in [
        (VOLUME, off, 1, "미정", "기록 안 함"),
        (off, on, 2, "기록 안 함", "기록"),
        (on, VOLUME, 0, "기록", "미정"),
    ]
    {
        let mut rows = Vec::new();
        assert_eq!(compare_fields(before, after, &mut rows), Some(Target::Magnetic(button)));
        assert_eq!(rows, [row("자기장 H", old, new)]);
    }
}
