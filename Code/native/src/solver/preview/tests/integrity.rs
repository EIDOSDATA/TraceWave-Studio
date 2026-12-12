//! @brief 손상된 축과 계획 자원 값을 미리보기와 봉인 조회에서 동일하게 거절한다.

use super::*;

/// @brief 축별 선 개수는 순서를 바꾸면 총 격자점과 메모리가 같더라도 다른 격자다.
#[test]
fn resource_mismatch_or_invalid_timeout_blocks_both_views()
{
    for (key, value) in [
        ("grid_line_counts", json!([64,90,49])),
        ("cells", json!(282_240)),
        ("port_excitations", json!(2)),
        ("threads", json!(1)),
        ("max_wall_time_seconds", Value::Null),
        ("max_wall_time_seconds", json!(0)),
        ("max_wall_time_seconds", json!(240.01)),
    ]
    {
        let mut input = plan(false);
        input["resource_estimate"][key] = value;
        assert!(matches!(preview_pcb(&input, false), Err(Error::Integrity(_))), "{key}");
        assert!(matches!(sealed_pcb_grid(&input), Err(Error::Integrity(_))), "{key}");
    }
}

/// @brief 중복 선, 흡수층 부족, 잘못된 급전 축은 좌표 접근과 비용 추정 전에 거절한다.
#[test]
fn invalid_coordinates_and_port_axis_stop_before_indexing()
{
    let mut duplicate = plan(false);
    duplicate["case"]["native"]["mesh_mm"][0][11] = json!(0.0);
    let mut short = plan(false);
    short["case"]["native"]["mesh_mm"][2] = json!([0.0,0.5,1.0]);
    short["resource_estimate"]["grid_line_counts"] = json!([90,64,3]);
    short["resource_estimate"]["cells"] = json!(11_214);
    let mut invalid_port = plan(true);
    invalid_port["case"]["native"]["ports"][1]["axis"] = json!(3);
    for input in [duplicate, short, invalid_port]
    {
        assert!(preview_pcb(&input, false).is_err());
        assert!(sealed_pcb_grid(&input).is_err());
    }
}
