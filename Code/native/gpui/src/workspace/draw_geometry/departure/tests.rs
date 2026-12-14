//! @brief 새 도형을 저장하기 전에는 불완전한 입력도 이탈 확인에서 보존한다.

use super::*;
use crate::board_scene::Endpoint;
use serde_json::json;

/// @brief 빈 원호 편집기를 여는 것만으로 변경이 생기지 않는다.
fn arc<'a>() -> DrawingInput<'a>
{
    DrawingInput
    {
        tool: Tool::Arc,
        layer: None,
        unit: LengthDisplayUnit::Millimeter,
        width: "",
        x: "",
        y: "",
        points: &[],
        constraints: false,
        clockwise: false,
    }
}

/// @brief 층이나 점이 없어도 새 원호의 선폭과 입력 중인 좌표를 원문대로 확인한다.
#[test]
fn reviews_arc_width_before_the_first_point()
{
    let drawing = Drawing::from_scene(&json!({}));
    let mut input = arc();
    assert!(input.comparisons(&drawing).is_empty());
    input.width = "0.8";
    let rows = input.comparisons(&drawing);
    assert_eq!(rows, [("선폭 (mm)".to_owned(), String::new(), "0.8".to_owned())]);
    input.width = " 0.80 ";
    input.x = "-";
    input.y = "1.";
    let rows = input.comparisons(&drawing);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].2, " 0.80 ");
    assert_eq!(rows[1].2, "-");
    assert_eq!(rows[2].2, "1.");
}

/// @brief 선폭을 입력하기 전에도 동명 층 선택과 방향, 구속 및 지정한 점의 차이를 보존한다.
#[test]
fn distinguishes_layer_options_and_precise_points()
{
    let first = Uuid::from_u128(1);
    let second = Uuid::from_u128(2);
    let drawing = Drawing::from_scene(&json!({"layers": [
        {"id":first, "role":"conductor", "label":"도체"},
        {"id":second, "role":"conductor", "label":"도체"}
    ]}));
    let mut input = DrawingInput { layer: Some(first), ..arc() };
    let rows = input.comparisons(&drawing);
    assert_eq!(rows.len(), 1);
    input.layer = Some(second);
    assert_ne!(rows, input.comparisons(&drawing));
    input.clockwise = true;
    input.constraints = true;
    let points = [DraftPoint { position: [0.0000001, 2.0], relation: None }];
    input.points = &points;
    let rows = input.comparisons(&drawing);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[1].2, "켬");
    assert_eq!(rows[2].2, "시계 방향");
    assert_eq!(rows[3].0, "중심 (mm)");
    assert_eq!(rows[3].2, "X 0.0000001 · Y 2");
    input.unit = LengthDisplayUnit::Micrometer;
    assert_eq!(input.comparisons(&drawing)[3].0, "중심 (µm)");
}

/// @brief 동일 좌표와 같은 이름을 가진 두 선의 구속 대상 및 참조 끝점을 구분한다.
#[test]
fn distinguishes_coincident_targets_and_endpoints()
{
    let first = Uuid::from_u128(1);
    let second = Uuid::from_u128(2);
    let shapes = [first, second].map(|id| json!({
        "id":id, "kind":"line_path", "label":"급전선", "start":[1.0,2.0], "end":[3.0,4.0], "width":0.3
    }));
    let drawing = Drawing::from_scene(&json!({"shapes": shapes}));
    let review = |id, anchor|
    {
        let relation = Relation::Coincident { id, anchor, endpoint: Endpoint::Start };
        let points = [DraftPoint { position: [1.0, 2.0], relation: Some(relation) }];
        DrawingInput { tool: Tool::Line, points: &points, ..arc() }.comparisons(&drawing)
    };
    let rows = review(first, Endpoint::Start);
    assert_eq!(rows[0].0, "시작점 (mm)");
    assert!(rows[0].2.contains("급전선"));
    assert_ne!(rows, review(second, Endpoint::Start));
    assert_ne!(rows, review(first, Endpoint::End));
}
