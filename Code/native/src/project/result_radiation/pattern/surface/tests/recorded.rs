//! @brief 436에 기록한 두 방사 격자에서 실제 방향과 공개 3D 투영을 비교한다.

use crate::{Project, RadiationObservable};
use crate::project::recorded_fixture::open_copy;
use serde_json::json;
use std::collections::BTreeSet;
use std::fs;

/// @brief 각 행의 이음과 인접 θ 선분을 확인하고 두 척도에서 같은 표본의 좌표를 대조한다.
fn check_grid(project: &Project, run: &str, frequency: usize, shape: [usize; 2], phi: usize) -> [String; 2]
{
    let before = fs::read(project.root.join("state.json")).unwrap();
    let source = json!({"kind":"solver", "artifact_id":run});
    let detail = project.describe_result(&source).unwrap();
    let pin = &detail["pin"];
    let grid = project.read_pinned_radiation_pattern(&source, pin, frequency, RadiationObservable::Total).unwrap();
    let [rows, columns] = shape;
    assert_eq!([grid.theta_deg.len(), grid.phi_deg.len()], shape);
    let edges = grid.surface_edges().collect::<BTreeSet<_>>();
    assert_eq!(edges.len(), (2 * rows - 1) * columns);
    assert_eq!(edges.len(), grid.surface_edges().count());
    for row in 0..rows
    {
        for column in 0..columns
        {
            let start = row * columns + column;
            assert!(edges.contains(&[start, row * columns + (column + 1) % columns]));
            if row + 1 < rows
            {
                assert!(edges.contains(&[start, start + columns]));
            }
        }
    }
    for (scale, floor) in [("linear_amplitude", None), ("db_amplitude", Some(-40.))]
    {
        let request = json!({"frequency_index":frequency, "theta_offset":1, "theta_limit":1, "display_scale":scale});
        let page = project.read_pinned_radiation(&source, pin, &request).unwrap();
        assert_eq!(page["pin"], *pin);
        assert_eq!(page["interpolation"], "none");
        assert_eq!(page["mesh_interpolation"], "display_only");
        assert_eq!(page["coordinate_unit"], "dimensionless_display");
        assert_eq!(page["frequency_hz"][frequency].as_f64(), Some([2.5e9, 2.8e9][frequency]));
        assert_eq!(page["theta_deg"][0].as_f64(), Some(grid.theta_deg[1]));
        for index in 0..columns
        {
            let point = grid.surface_point(1, index, floor).unwrap();
            let expected = &page["projection"][0][index];
            assert_eq!(page["phi_deg"][index].as_f64(), Some(grid.phi_deg[index]));
            assert_eq!(expected["xyz"], json!(point.xyz));
            assert_eq!(expected["radius"].as_f64(), Some(point.radius));
            assert_eq!(expected["amplitude"].as_f64(), Some(point.amplitude));
            assert_eq!(expected["db"].as_f64(), point.relative_db);
            assert_eq!(expected["clipped"], point.clipped);
            assert_eq!(expected["color"].as_f64(), Some(match floor
            {
                Some(minimum) => point.relative_db.unwrap_or(minimum).max(minimum),
                None => point.amplitude,
            }));
        }
    }
    let sample = grid.sample(1, phi).unwrap();
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), before);
    [format!("{:.8}", sample.normalized_amplitude), format!("{:.8}", sample.decibels.unwrap())]
}

/// @brief 37×72 및 7×12 격자를 사본에서 열고 2.5 GHz와 2.8 GHz의 승인 표시값을 복원한다.
#[test]
#[ignore = "TRACEWAVE_D22_CUT에 436 승인 사본 Rust와 격자 방사 연구가 필요합니다."]
fn approved_surface_matches_both_scales_and_frequencies()
{
    let root = tempfile::tempdir().unwrap();
    let first = open_copy("TRACEWAVE_D22_CUT", root.path(), "Rust",
        "55e8d2a5c5622f3bfc8a8b52c041b4fd17b2c8d93727b0c5b308e5de79b0f1ae");
    let first_value = check_grid(&first, "dac41227-1d0d-4f5f-b487-d479ca358cd5", 0, [37, 72], 1);
    assert_eq!(first_value, ["0.99991014", "-0.00078055"]);
    let second = open_copy("TRACEWAVE_D22_CUT", root.path(), "격자 방사 연구",
        "d24124950df0a36c4a8c6e0ca1e9b0f03d5eff0b63624f1bb6779793da5c8540");
    let second_value = check_grid(&second, "393874f0-eda9-43a6-a51b-5002e63d7fdb", 1, [7, 12], 0);
    assert_eq!(second_value, ["0.90337609", "-0.88262812"]);
}
