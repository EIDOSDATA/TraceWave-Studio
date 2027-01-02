//! @brief 화면에 표시할 원본 위치와 관통 범위, 슬롯 경로 및 원문 미정값을 검사한다.

use super::{PAGE, Page, Uuid, json, position, values};

/// @brief 표시 순서와 목록 길이가 바뀌어도 사라진 원본을 임의의 같은 순번으로 연결하지 않는다.
#[test]
fn drill_position_is_bound_to_the_selected_source()
{
    let first = Uuid::from_u128(7);
    let last = Uuid::from_u128(27);
    let items = [json!({"id":first}), json!({"id":last})];
    assert_eq!(position(&items, None), Some(0));
    assert_eq!(position(&items, Some(last)), Some(1));
    assert_eq!(position(&items[..1], Some(last)), Some(0));
    assert_eq!(position(&[], Some(last)), None);
}

/// @brief 원본의 공구, 벽 두께와 XNC 완성 폭이 서로 다른 값임을 명시한다.
#[test]
fn drill_route_separates_tool_wall_and_finished_width()
{
    let row = json!({"name":"회전 슬롯","kind":"capsule","plating":"plated","tool_diameter_mm":0.46,
        "finished_width_mm":0.4,"finished_length_mm":1.1,"plating_thickness_mm":0.03,
        "output":{"file":"plated.xnc","function":"Plated,1,2,PTH","finished_width_mm":0.4,
            "path":{"start_mm":[44.696891,19.825],"end_mm":[45.303109,20.175]}}});
    assert_eq!(values::description(&row),
        "회전 슬롯 · 도금 PTH · 공구 0.46 mm · 폭 0.4 mm, 전체 길이 1.1 mm · 도금 두께 0.03 mm · plated.xnc · Plated,1,2,PTH · XNC 치수 0.4 mm");
    assert_eq!(values::path(&row), "슬롯 중심 경로 · G00 X44.696891 Y19.825000 → G01 X45.303109 Y20.175000 mm");
    assert_eq!(values::check(&row), "직선 슬롯");
}

/// @brief 행과 속성의 도금 두께는 공구 지름이나 XNC 완성 폭으로 보충하지 않는다.
#[test]
fn selected_wall_distinguishes_unspecified_and_unplated_drills()
{
    let mut slot = json!({"kind":"capsule","plating":"plated","tool_diameter_mm":0.46,
        "finished_width_mm":0.4,"output":{"finished_width_mm":0.4}});
    assert_eq!(values::wall(&slot), "원본 도금 두께 미정");
    slot["plating_thickness_mm"] = json!(0.03);
    assert_eq!(values::wall(&slot), "원본 도금 두께 0.03 mm");
    slot["plating"] = json!("unplated");
    assert_eq!(values::wall(&slot), "원본 도금 두께 비도금");
}

/// @brief 마지막 쪽의 첫 행에 선택을 두고 다음 행에 초점만 이동할 때에는 슬롯의 원본을 유지한다.
#[test]
fn last_page_keeps_the_slot_until_the_via_is_selected()
{
    let drills: Vec<_> = (1..=PAGE + 2).map(|id| json!({"id":Uuid::from_u128(id as u128)})).collect();
    let slot = Uuid::from_u128((PAGE + 1) as u128);
    let via = Uuid::from_u128((PAGE + 2) as u128);
    let mut page = Page::default();
    let previous = page.id;
    assert!(page.select(previous, &drills, PAGE, slot));
    let last = page.id;
    assert!(!page.select(previous, &drills, PAGE + 1, via));
    assert_eq!(position(&drills, page.selected), Some(PAGE));
    assert!(page.select(last, &drills, PAGE + 1, via));
    assert_eq!(page.id, last);
    assert_eq!(position(&drills, page.selected), Some(PAGE + 1));
}

/// @brief 공구가 비어 있는 NPTH는 완성 지름을 공구로 읽지 않으며 부분 관통에는 출력 파일을 가정하지 않는다.
#[test]
fn drill_missing_values_and_partial_span_never_invent_an_output()
{
    let hole = json!({"plating":"unplated","finished_diameter_mm":1.0,
        "output":{"file":"nonplated.xnc","function":"NonPlated,1,2,NPTH","finished_width_mm":1.0}});
    assert_eq!(values::check(&hole), "공구 미정");
    assert!(values::description(&hole).contains("비도금 NPTH · 공구 미정 · 완성 지름 1 mm"));
    let via = json!({"kind":"via","span":{"through":false,"conductor_count":3,
        "start":{"number":3,"name":"하부"},"end":{"number":2,"name":"상부"}}});
    assert_eq!(values::check(&via), "부분 관통");
    assert_eq!(values::span(&via), "부분 관통 · L3 하부 → L2 상부 · 도체 3층");
    assert_eq!(values::destination(&via), "생성 파일 미확정");
    assert_eq!(values::path(&via), "XNC 좌표 미확정 · 부분 관통에는 층별 XNC 드릴 파일이 필요합니다.");
    assert_eq!(values::plating(&via), "도금 미정");
}

/// @brief 미정이나 전층 관통의 좌표 누락에는 부분 관통 전용 안내를 붙이지 않는다.
#[test]
fn missing_coordinates_distinguish_partial_drill_files()
{
    for span in [json!(null), json!({"through":true})]
    {
        assert_eq!(values::path(&json!({"span":span})), "XNC 좌표 미확정");
    }
    let assigned = json!({"span":{"through":false},"output":{"file":"layers.xnc"}});
    assert_eq!(values::path(&assigned), "XNC 좌표 미확정");
    let center = json!({"span":{"through":false},"output":{"path":{"center_mm":[3.25,4.5]}}});
    assert_eq!(values::path(&center), "중심 · X3.250000 Y4.500000 mm");
}

/// @brief 같은 쪽의 선택은 보존하고 다른 쪽을 다녀온 이전 요청은 동일한 원본이어도 거절한다.
#[test]
fn drill_page_expires_only_when_leaving_the_page()
{
    let drills: Vec<_> = (1..=PAGE + 1).map(|id| json!({"id":Uuid::from_u128(id as u128)})).collect();
    let mut page = Page::default();
    let first = page.id;
    let slot = Uuid::from_u128(2);
    let last = Uuid::from_u128((PAGE + 1) as u128);
    assert!(page.select(first, &drills, 1, slot));
    assert_eq!(page.id, first);
    assert!(page.select(first, &drills, PAGE, last));
    let second = page.id;
    assert_ne!(first, second);
    assert!(!page.select(first, &drills, 1, slot));
    assert_eq!(page.selected, Some(last));
    assert!(page.select(second, &drills, 0, Uuid::from_u128(1)));
    assert_ne!(first, page.id);
    assert!(!page.select(first, &drills, PAGE, last));
    assert!(!page.select(page.id, &drills, 0, slot));
    assert!(!page.select(page.id, &drills, drills.len(), slot));
    assert_eq!(page.selected, Some(Uuid::from_u128(1)));
}

/// @brief 표에서 미정 공구와 완성 지름 또는 폭과 전체 길이를 다른 항목으로 분리한다.
#[test]
fn drill_table_separates_tool_from_hole_and_slot()
{
    let hole = json!({"finished_diameter_mm":1.0});
    let slot = json!({"kind":"capsule","tool_diameter_mm":0.46,"finished_width_mm":0.4,"finished_length_mm":1.1});
    assert_eq!(values::dimensions(&hole), ["공구 미정", "지름 1 mm"]);
    assert_eq!(values::dimensions(&slot), ["공구 0.46 mm", "폭 0.4 mm", "길이 1.1 mm"]);
}
