//! @brief 내부 필드의 봉인 수량과 모니터·단면·표본 범위가 다를 때 잘못된 표시를 막는다.

use super::*;

/// @brief 4096점은 허용하고 축과 다른 점 수, 마지막 변의 끝점 누락 및 실제 상한 초과를 구분한다.
#[test]
fn grid_count_mismatch_is_distinct_from_the_point_limit() -> Result<()>
{
    let mesh = std::array::from_fn(|_| (0..18).map(f64::from).collect::<Vec<_>>());
    let shape = layout::recorded_shape(&mesh, [0;3], [15;3], &json!(4096))?;
    assert_eq!(shape, [16;3]);
    for count in [Value::Null, json!(4095), json!(4097)]
    {
        assert!(matches!(layout::recorded_shape(&mesh, [0;3], [15;3], &count), Err(Error::Integrity(_))));
    }
    assert!(matches!(layout::recorded_shape(&mesh, [0;3], [17,1,1], &json!(72)), Err(Error::Integrity(_))));
    assert!(matches!(layout::recorded_shape(&mesh, [0;3], [16,15,15], &json!(4352)), Err(Error::Resource(_))));
    Ok(())
}

/// @brief 요청한 모니터와 자료가 다르거나 봉인한 격자와 기록 좌표가 다르면 조회를 거절한다.
#[test]
fn different_monitor_or_axis_cannot_relabel_the_slice() -> Result<()>
{
    let samples = recorded(FieldMonitor::Electric, [vec![0.0,1.0,2.0],vec![0.0,1.0,2.0],vec![1.5,2.0]])?;
    let wrong = selection("probe_magnetic", 'z', 'z', 0, [2,2], 1);
    assert!(matches!(page(&samples, &wrong), Err(Error::Integrity(_))));
    let recording = json!({"start_mm":[0.0],"stop_mm":[1.0]});
    let axis = layout::component_axis(&recording, 0, false, &[0.0,1.0,2.0], &[0.0,1.25]);
    assert!(matches!(axis, Err(Error::Integrity(_))));
    Ok(())
}

/// @brief 기록하지 않은 주파수나 단면, 넘치는 ROI와 빈 범위, 잘못된 간격은 대체하지 않는다.
#[test]
fn invalid_section_does_not_snap_to_another_sample() -> Result<()>
{
    let samples = recorded(FieldMonitor::Electric, [vec![0.0,1.0,2.0],vec![0.0,1.0,2.0],vec![1.5,2.0]])?;
    for (pointer, value) in [
        ("/frequency_index",1), ("/plane/index",1), ("/roi/u_start",usize::MAX),
        ("/roi/v_count",0), ("/roi/u_count",3), ("/stride",0), ("/stride",100_001),
    ]
    {
        let mut input = selection("probe_electric", 'x', 'z', 0, [2,2], 1);
        *input.pointer_mut(pointer).unwrap() = json!(value);
        assert!(matches!(page(&samples, &input), Err(Error::Schema(_))), "{pointer}");
    }
    Ok(())
}
