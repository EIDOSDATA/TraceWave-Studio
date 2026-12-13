//! @brief 표시 이름과 층의 배열 순서에 의존하지 않는 도형 문맥을 확인한다.

use super::{Error, Uuid, describe};
use serde_json::json;

/// @brief 같은 이름이 있더라도 선택한 도형의 식별자와 비아 양 끝층을 따른다.
#[test]
fn geometry_description_uses_selected_id_and_ordered_via_endpoints()
{
    let arc = Uuid::from_u128(1);
    let via = Uuid::from_u128(2);
    let top = Uuid::from_u128(3);
    let bottom = Uuid::from_u128(4);
    let document = json!({
        "stackup":[{"id":bottom,"name":"하부 동박"},{"id":top,"name":"Test outer conductor"}],
        "geometry":[
            {"id":via,"name":"공통","kind":"via","layer_id":top,"end_layer_id":bottom},
            {"id":arc,"name":"공통","kind":"arc_path","layer_id":top}
        ]
    });
    assert_eq!(describe(&document, arc).unwrap(), "원호 · Test outer conductor");
    assert_eq!(describe(&document, via).unwrap(), "비아 · Test outer conductor → 하부 동박");
    assert!(matches!(describe(&document, top), Err(Error::Conflict(_))));
}

/// @brief 미기록 종류와 불완전한 층 참조를 다른 도형이나 임의의 층으로 대체하지 않는다.
#[test]
fn geometry_description_distinguishes_missing_and_unknown_layers()
{
    let id = Uuid::from_u128(1);
    let layer = Uuid::from_u128(2);
    let mut document = json!({
        "stackup":[{"id":layer,"name":""}],
        "geometry":[{"id":id,"kind":"unrecognized"}]
    });
    assert_eq!(describe(&document, id).unwrap(), "도체 · 층 미지정");
    document["geometry"][0]["kind"] = json!("via");
    document["geometry"][0]["layer_id"] = json!(layer);
    document["geometry"][0]["end_layer_id"] = json!(Uuid::from_u128(3));
    assert_eq!(describe(&document, id).unwrap(), "비아 · 층 이름 미지정 → 층 확인 불가");
}
