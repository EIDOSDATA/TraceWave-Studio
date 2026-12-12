//! @brief 시안 32의 단일·두 급전 격자, 1 mm 급전 간극과 자원 추정의 일관성을 검증한다.

use super::*;

mod integrity;

/// @brief 기록 436과 같은 축별 선 개수에 비균일 간격을 넣은 합성 계획을 만든다.
fn plan(two_ports: bool) -> Value
{
    let (lines, cells, steps, gap_cells, schema) = if two_ports
    {
        ([72,58,45], 178_068, 20_000, 4, crate::solver::TWO_PORT_SCHEMA)
    }
    else
    {
        ([90,64,49], 269_136, 12_000, 2, crate::solver::SINGLE_PORT_SCHEMA)
    };
    let planar = |count: i32|
    {
        (0..count).map(|index|
        {
            match index
            {
                0..=10 => f64::from(index - 10) * 1.5,
                11 => 0.100481,
                _ => f64::from(index - 11) * 1.5,
            }
        }).collect::<Vec<_>>()
    };
    let z = (0..lines[2]).map(|index| f64::from(index - 10) / f64::from(gap_cells)).collect::<Vec<_>>();
    let mut ports = vec![json!({
        "id":"00000000-0000-0000-0000-000000000001","name":"급전 1","reference_plane":"입력",
        "resistance_ohm":50.0,"axis":2,"start_mm":[1.5,1.5,0.0],"stop_mm":[1.5,1.5,1.0]
    })];
    if two_ports
    {
        ports.push(json!({
            "id":"00000000-0000-0000-0000-000000000002","name":"급전 2","reference_plane":"출력",
            "resistance_ohm":50.0,"axis":2,"start_mm":[3.0,1.5,1.0],"stop_mm":[3.0,1.5,0.0]
        }));
    }
    let native = json!({
        "schema":schema,"name":"합성 격자","mesh_mm":[planar(lines[0]),planar(lines[1]),z],
        "properties":[{"model":"dielectric","epsilon_r":4.0,"conductivity_s_m":0.0,
            "start_mm":[0.0,0.0,0.0],"stop_mm":[4.5,4.5,1.0]}],
        "ports":ports,"frequency_hz":[1e9,2e9],"gaussian_hz":[1.5e9,1e9],
        "timesteps":steps,"end_criterion":1e-5,"boundary_conditions":vec!["PML_8";6]
    });
    json!({
        "source_semantics":{"geometry":[],"stackup":[{"id":"기판","name":"유전체"}]},
        "resource_estimate":{"grid_line_counts":lines,"cells":cells,"port_excitations":ports.len(),
            "threads":2,"max_wall_time_seconds":240},
        "case":{"native":native,"public_settings":{"grid_mm":1.5},"projection":{
            "auto_mesh":{"physical_board_bounds_mm":[[0.0,4.5],[0.0,4.5],[0.0,1.0]],
                "max_excitation_hz":2.5e9,"max_epsilon_r":4.0,"model_wavelength_mm":59.9584916},
            "property_sources":[{"property_index":0,"layer_id":"기판"}]
        }}
    })
}

/// @brief 저장용 축 해시와 검토용 축 해시, 격자점과 셀 개수, 두 방향의 급전 간극을 대조한다.
#[test]
fn one_and_two_ports_keep_nonuniform_grid_and_estimates() -> Result<()>
{
    for (two_ports, points, memory, low, high, gap_cells) in [
        (false, 282_240, 179_376_128, 132.82, 398.46, 2),
        (true, 187_920, 164_284_928, 294.78, 884.33, 4),
    ]
    {
        let input = plan(two_ports);
        let sealed = sealed_pcb_grid(&input)?;
        let result = preview_pcb(&input, false)?;
        let mesh = &result["mesh"];
        assert_eq!(sealed["lines_sha256"], mesh["lines_sha256"]);
        assert_eq!(sealed["grid_line_counts"], input["resource_estimate"]["grid_line_counts"]);
        assert_eq!(mesh["axes"]["x"]["min_cell_mm"], 0.100481);
        assert_eq!(mesh["axes"]["x"]["max_cell_mm"], 1.5);
        assert_eq!(mesh["axes"]["z"]["pml_cells"], json!([8,8]));
        let intervals = mesh["interval_report"]["intervals"].as_array().unwrap();
        assert_eq!(intervals.len(), 4 + usize::from(two_ports));
        for gap in &intervals[3..]
        {
            assert_eq!(gap["kind"], "feed_gap");
            assert_eq!(gap["axis"], "z");
            assert_eq!(gap["bounds_mm"], json!([0.0,1.0]));
            assert_eq!(gap["first_line"], 10);
            assert_eq!(gap["cells"], gap_cells);
            assert_eq!(gap["full_cells"], gap_cells);
        }
        let cost = &result["execution_estimate"];
        assert_eq!(result["estimated"]["estimated_grid_points"], points);
        assert_eq!(result["estimated"]["estimated_memory_bytes"], memory);
        assert_eq!(cost["memory_bytes"], memory);
        assert_eq!(cost["plan_wall_limit_seconds"], 240);
        assert!((cost["wall_seconds_low"].as_f64().unwrap() - low).abs() < 0.005);
        assert!((cost["wall_seconds_high"].as_f64().unwrap() - high).abs() < 0.005);
    }
    Ok(())
}

/// @brief 시간 한도를 낮춰도 필요 작업량으로 추정한 소요 시간과 격자는 변하지 않는다.
#[test]
fn a_tighter_plan_limit_does_not_shorten_the_work_estimate() -> Result<()>
{
    let mut input = plan(true);
    let initial = preview_pcb(&input, false)?;
    input["resource_estimate"]["max_wall_time_seconds"] = json!(87.5);
    let revised = preview_pcb(&input, false)?;
    assert_eq!(revised["estimated"]["max_wall_time_seconds"], 87.5);
    assert_eq!(revised["execution_estimate"]["plan_wall_limit_seconds"], 87.5);
    for key in ["wall_seconds_low", "wall_seconds_high", "memory_bytes", "raw_output_bytes"]
    {
        assert_eq!(initial["execution_estimate"][key], revised["execution_estimate"][key]);
    }
    assert_eq!(revised["mesh"]["lines_sha256"], initial["mesh"]["lines_sha256"]);
    Ok(())
}
