//! @brief 도체층 시작 방향, 부분 관통 및 실제 XNC 격자 정밀도를 확인한다.

use super::*;

/// @brief 도체층을 하나 더 쌓았을 때 같은 비아의 양 끝은 새 전체 관통으로 바뀌지 않는다.
#[test]
fn drill_review_preserves_source_direction_on_a_wider_stack()
{
    let layers = [json!({"id":"bottom"}), json!({"id":"top"}), json!({"id":"third"})];
    let conductors = layers.iter().collect::<Vec<_>>();
    let via = json!({"kind":"via","layer_id":"bottom","end_layer_id":"top"});
    let normal = span(&conductors[..2], &via);
    assert_eq!(normal["through"], true);
    assert_eq!(normal["start"]["number"], 2);
    assert_eq!(normal["end"]["number"], 1);
    let partial = span(&conductors, &via);
    assert_eq!(partial["through"], false);
    assert_eq!(partial["start"]["number"], 3);
    assert_eq!(partial["end"]["number"], 2);
    assert_eq!(partial["start"]["id"], "bottom");
    assert_eq!(partial["end"]["id"], "top");
    assert!(span(&conductors[..1], &via).is_null());
}

/// @brief 관통 선언이 없는 홀은 원본 범위 미정으로 두고 실제 선언만 모든 도체에 연결한다.
#[test]
fn drill_review_requires_explicit_hole_span()
{
    let bottom = json!({"id":"bottom"});
    let top = json!({"id":"top"});
    let conductors = [&bottom, &top];
    let hole = json!({"span":{"kind":"through_base_stackup"}});
    assert!(span(&[], &hole).is_null());
    assert!(span(&conductors, &json!({})).is_null());
    let full = span(&conductors, &hole);
    assert_eq!(full["through"], true);
    assert_eq!(full["start"]["number"], 1);
    assert_eq!(full["end"]["number"], 2);
}

/// @brief 회전 슬롯의 실제 양 끝과 음수 중심 좌표를 원본 공구 지름과 별도로 읽는다.
#[test]
fn drill_review_reads_the_same_metric_grid_as_the_writer()
{
    let slot = model::DrillShape::Slot {start:[44_696_891, 19_825_000], end:[45_303_109, 20_175_000]};
    assert_eq!(path(&slot), json!({"start_mm":[44.696891,19.825],"end_mm":[45.303109,20.175]}));
    let circle = model::DrillShape::Circle([-1, 1_200_000]);
    assert_eq!(path(&circle), json!({"center_mm":[-0.000001,1.2]}));
}
