//! @brief 화면에 표시할 원본 위치와 관통 범위, 슬롯 경로 및 원문 미정값을 검사한다.

use super::{Uuid, json, position, values};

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
    assert_eq!(values::path(&via), "XNC 좌표 미확정");
    assert_eq!(values::plating(&via), "도금 미정");
}
