//! @brief 시안 43의 실제 축별 좌표, 단면 표본과 색 범례를 합성 복소장으로 검증한다.

use super::*;

mod integrity;

/// @brief 합성 기본 격자에서 기록한 E 또는 H 좌표와 성분별 위치를 구한다.
fn recorded(monitor: FieldMonitor, lines: [Vec<f64>;3]) -> Result<FieldSamples>
{
    let magnetic = monitor.magnetic();
    let shape = lines.each_ref().map(|axis| axis.len() - 1);
    let primary_mm: [Vec<f64>;3] = std::array::from_fn(|axis|
    {
        if magnetic
        {
            lines[axis].windows(2).map(|pair| (pair[0] + pair[1]) * 0.5).collect()
        }
        else
        {
            lines[axis][..shape[axis]].to_vec()
        }
    });
    let recording = json!({
        "start_mm":primary_mm.each_ref().map(|axis| axis[0]),
        "stop_mm":primary_mm.each_ref().map(|axis| axis[axis.len() - 1])
    });
    let mut component_axis_mm = std::array::from_fn(|_| Vec::new());
    for axis in 0..3
    {
        component_axis_mm[axis] = layout::component_axis(&recording, axis, magnetic, &lines[axis], &primary_mm[axis])?;
    }
    Ok(FieldSamples
    {
        monitor, shape, primary_mm, component_axis_mm, frequency_hz:2.5e9,
        source:json!({"path":monitor.file()}),
        data:vec![[0.0,0.0]; 3 * shape.iter().product::<usize>()],
    })
}

/// @brief 원본 모니터, 성분, 고정 축과 표시할 실제 인덱스 범위를 지정한다.
fn selection(id: &str, component: char, normal: char, index: usize, size: [usize;2], stride: usize) -> Value
{
    json!({
        "monitor_id":id,"component":component,"frequency_index":0,"stride":stride,
        "plane":{"normal_axis":normal,"index":index},
        "roi":{"u_start":0,"u_count":size[0],"v_start":0,"v_count":size[1]}
    })
}

/// @brief 선택 원문을 실제 요청 자료형과 동일하게 읽고 같은 단면을 조회한다.
fn page(samples: &FieldSamples, selection: &Value) -> Result<Value>
{
    let request = serde_json::from_value(selection.clone())?;
    samples.page(&request, selection)
}

/// @brief 검증 기록 436의 Hz 좌표와 복소값, 440의 2칸 간격에서 범례가 반환한 범위만 따르는지 확인한다.
#[test]
fn magnetic_xy_keeps_dual_coordinates_phase_and_returned_peak() -> Result<()>
{
    let mut samples = recorded(FieldMonitor::Magnetic, [
        vec![21.0,22.0,23.0,24.0,25.0], vec![4.0,4.5,5.0,5.5,6.0,6.5,7.0], vec![1.5,2.0]
    ])?;
    let marker = [3.03046298e-13,-1.15457909e-13];
    samples.data[2*4*6 + 3*6 + 4] = marker;
    samples.data[2*4*6 + 1] = [4.36048976e-13,0.0];
    samples.data[2*4*6] = [0.0,1e-13];
    let full = page(&samples, &selection("probe_magnetic", 'z', 'z', 0, [4,6], 1))?;
    assert_eq!(full["unit"], "A*s/m");
    assert_eq!(full["frequency_hz"], 2.5e9);
    assert_eq!(full["normal_position_mm"], 1.5);
    assert_eq!(full["u_coordinates_mm"][3], 24.5);
    assert_eq!(full["v_coordinates_mm"][4], 6.25);
    assert_eq!(full["values_ri"][4][3], json!(marker));
    assert!((full["phase_deg"][4][3].as_f64().unwrap() + 20.85638980).abs() < 1e-7);
    assert_eq!(full["color_range"], json!([0.0,4.36048976e-13]));
    let sparse = page(&samples, &selection("probe_magnetic", 'z', 'z', 0, [4,6], 2))?;
    assert_eq!(sparse["u_indices"], json!([0,2]));
    assert_eq!(sparse["v_indices"], json!([0,2,4]));
    assert_eq!(sparse["color_range"], json!([0.0,1e-13]));
    assert_eq!(sparse["color_scope"], "returned_page_magnitude");
    assert_eq!(sparse["source_ref"], samples.source);
    Ok(())
}

/// @brief Ex의 변 중앙과 고정한 기본 Z선을 구분하고 영 표본과 비유한 표본의 상태를 보존한다.
#[test]
fn electric_xy_preserves_staggered_edges_and_masked_values() -> Result<()>
{
    let mut samples = recorded(FieldMonitor::Electric, [
        vec![21.0,22.0,23.0,24.0,25.0,25.5], vec![4.0,4.5,5.0,5.5,6.0,6.5,7.0,7.5], vec![2.0,2.5]
    ])?;
    samples.data[2*7 + 2] = [f64::NAN,1.0];
    let input = selection("probe_electric", 'x', 'z', 0, [5,7], 2);
    let result = page(&samples, &input)?;
    assert_eq!(result["selection"], input);
    assert_eq!(result["normal_position_mm"], 2.0);
    assert_eq!(result["u_coordinates_mm"], json!([21.5,23.5,25.25]));
    assert_eq!(result["v_coordinates_mm"], json!([4.0,5.0,6.0,7.0]));
    assert_eq!(result["state"][0][0], "zero_magnitude_phase_undefined");
    assert!(result["phase_deg"][0][0].is_null());
    assert_eq!(result["state"][1][1], "nonfinite");
    for key in ["values_ri", "magnitude", "phase_deg", "color"]
    {
        assert!(result[key][1][1].is_null());
    }
    assert_eq!(result["interpolation"], "none");
    Ok(())
}

/// @brief 비균일 체적에서 세 Z 위치를 순회하고 XZ 단면에서도 동일한 원래 표본을 찾는다.
#[test]
fn volume_xy_and_xz_share_the_recorded_complex_sample() -> Result<()>
{
    let mut samples = recorded(FieldMonitor::Electric, [
        vec![21.25,21.5,22.0,22.5,23.0,23.5,24.0,24.5],
        vec![4.0,4.25,4.5,4.75,5.0,5.25,5.5,5.75,6.0,6.25],
        vec![2.5,2.75,3.0,3.25]
    ])?;
    let marker = [4.32419118e-12,-2.35328445e-12];
    samples.data[2] = marker;
    for (index, position) in [2.5,2.75,3.0].into_iter().enumerate()
    {
        let row = page(&samples, &selection("probe_electric", 'x', 'z', index, [7,9], 1))?;
        assert_eq!(row["normal_position_mm"], position);
        assert_eq!(row["u_coordinates_mm"][0], 21.375);
        assert_eq!(row["v_coordinates_mm"][0], 4.0);
        assert_eq!(row["unit"], "V*s/m");
        if index == 2
        {
            assert_eq!(row["values_ri"][0][0], json!(marker));
            assert!((row["phase_deg"][0][0].as_f64().unwrap() + 28.55564175).abs() < 1e-7);
        }
    }
    let xz = page(&samples, &selection("probe_electric", 'x', 'y', 0, [7,3], 1))?;
    assert_eq!(xz["v_axis"], "z");
    assert_eq!(xz["values_ri"][2][0], json!(marker));
    Ok(())
}
