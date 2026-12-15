//! @brief 층의 순서·표시 이름·재료가 달라도 같은 ID만 단면과 구성 표 사이에 연결한다.

use super::*;
use crate::workspace::stack_editor::model::Fields;
use serde_json::json;

/// @brief 단면은 높은 Z부터, 표는 낮은 Z부터 내려가며 경계 밖으로 순환하지 않는다.
#[test]
fn diagram_and_table_follow_their_own_visual_order()
{
    let [base, middle, top] = [14, 30, 3].map(Uuid::from_u128);
    let order = [base, middle, top];
    assert_eq!(neighbor(&order, top, Place::Strip, true), Some(middle));
    assert_eq!(neighbor(&order, middle, Place::Strip, false), Some(top));
    assert_eq!(neighbor(&order, middle, Place::Table, false), Some(base));
    assert_eq!(neighbor(&order, base, Place::Table, true), Some(middle));
    assert_eq!(neighbor(&order, base, Place::Strip, true), None);
    assert_eq!(neighbor(&order, top, Place::Table, true), None);
    assert_eq!(neighbor(&order, Uuid::nil(), Place::Strip, false), None);
    assert_eq!(neighbor(&[], base, Place::Table, false), None);
}

/// @brief 호칭이 같아도 정상 ID를 유지하고 누락과 중복은 모두 선택에서 뺀다.
#[test]
fn ambiguous_layer_ids_do_not_redirect_to_another_row()
{
    let a = Uuid::from_u128(1);
    let b = Uuid::from_u128(2);
    let entries = json!([{"id":a,"name":"동박"},{"id":b,"name":"동박"},{"name":"동박"},
        {"id":"오류"},{"id":a,"name":"다른 층"}]);
    assert_eq!(identities(rows(&entries)), vec![None, Some(b), None, None, None]);
}

/// @brief 같은 재료와 이름을 쓰는 층도 각 층의 고유한 치수와 음수·영·미정을 그대로 표시한다.
#[test]
fn same_material_does_not_merge_selected_intervals()
{
    let material = Uuid::from_u128(2);
    let report = json!({"stack_review":{"rows":[
        {"id":Uuid::from_u128(14),"name":"층","material_id":material,"thickness":0.001,"z_min":-0.001,"z_max":0.0},
        {"id":Uuid::from_u128(3),"name":"층","material_id":material,"thickness":0.000035,"z_min":0.0,"z_max":0.000035},
        {"id":Uuid::from_u128(4),"name":"다음 층","thickness":null,"z_min":0.000035,"z_max":null}
    ]}});
    let source = Source
    {
        revision: Uuid::nil(),
        report,
        fields: Fields { nominal: "1.1".into(), scope: "with_surfaces".into(), reason: String::new() },
        materials: HashMap::from([(material.to_string(), "시험 재료".into())]),
    };
    let layers = rows(&source.report["stack_review"]["rows"]);
    assert_eq!(identities(layers).iter().flatten().count(), 3);
    assert!(summary(&source, &layers[0]).contains("시험 재료 · 두께 1 mm · Z -1 ~ 0 mm"));
    assert!(summary(&source, &layers[1]).contains("시험 재료 · 두께 0.035 mm · Z 0 ~ 0.035 mm"));
    assert!(summary(&source, &layers[2]).contains("미정 · 두께 미정 · Z 0.035 ~ 미정"));
}
