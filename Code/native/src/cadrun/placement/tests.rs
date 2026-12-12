//! @brief STEP 외부 물체의 누락·중복과 근거점 거리의 허용차를 검증한다.

use super::{TOLERANCE_MM, check_publication};
use crate::cadrun::validate_step_report;
use serde_json::{Value, json};

/// @brief 기판과 외부 물체 사이의 거리를 3·4·5 mm 직각삼각형으로 구성한다.
fn evidence() -> (Value, Value, Value)
{
    let mapping = json!([{"id":"board","role":"dielectric"},{"id":"case","role":"environment"}]);
    let gap = json!({
        "id":"case","nearest_id":"board","clearance_mm":5.,"material_id":"material",
        "relation":"separated","electrical_connection":"not_evaluated",
        "witness_points_mm":[[1.,2.,3.],[4.,2.,7.]]
    });
    let input = json!({
        "body_ids":["board","case"],"solid_count":2,"via_contacts":[],"environment_placement":[gap]
    });
    let report = json!({
        "status":"passed_same_kernel","kernel_independent":false,"linear_tolerance_mm":TOLERANCE_MM,
        "reader":"OCCT STEPCAFControl_Reader","via_contacts":[],"environment_placement":[gap],
        "brep":{"solid_count":2,"max_bounds_error_mm":0.,"volume_mm3":3.,"volume_error_mm3":0.},
        "bodies":[
            {"id":"case","solid_count":1,"volume_mm3":2.,"max_bounds_error_mm":0.,"volume_error_mm3":0.},
            {"id":"board","solid_count":1,"volume_mm3":1.,"max_bounds_error_mm":0.,"volume_error_mm3":0.,
                "section_loop_count":1,"through_hole_count":0,"section_area_tolerance_mm2":1e-6,
                "section_area_error_mm2":0.,"center_error_mm":0.,"thickness_error_mm":0.}
        ]
    });
    (mapping, input, report)
}

/// @brief 몸체 순서와 관계없이 한 물체의 검사 행은 한 번만 허용하고 잘못된 추가 행도 거절한다.
#[test]
fn duplicate_or_missing_placements_cannot_hide_behind_valid_rows()
{
    let (mapping, input, report) = evidence();
    check_publication(&mapping, &report).unwrap();
    validate_step_report(&report, &input).unwrap();
    let row = &input["environment_placement"][0];
    for invalid in [json!([]), json!([row, row]), json!([null, row]), json!({})]
    {
        let mut changed = report.clone();
        changed["environment_placement"] = invalid.clone();
        assert!(check_publication(&mapping, &changed).is_err());
        assert!(validate_step_report(&changed, &input).is_err());
        let mut source = input.clone();
        source["environment_placement"] = invalid;
        assert!(validate_step_report(&report, &source).is_err());
    }
    let mut duplicate = report.clone();
    duplicate["bodies"][0]["id"] = json!("board");
    assert!(check_publication(&mapping, &duplicate).is_err());
    let mut source = input;
    source["body_ids"] = json!(["case","board","case"]);
    assert!(validate_step_report(&report, &source).is_err());
}

/// @brief 같은 거리의 다른 근거점은 허용하고 수치상 간격과 실제 거리가 불일치하면 거절한다.
#[test]
fn witness_distance_is_checked_in_three_dimensions()
{
    let (mapping, input, mut report) = evidence();
    let points = |gap| json!([[1., 0., 2.], [1., gap, 2.]]);
    for (delta, accepted) in [(0., true), (0.5e-6, true), (2e-6, false), (-2e-6, false)]
    {
        report["environment_placement"][0]["witness_points_mm"] = points(5. + delta);
        assert_eq!(check_publication(&mapping, &report).is_ok(), accepted);
        assert_eq!(validate_step_report(&report, &input).is_ok(), accepted);
    }
    let mut changed = input.clone();
    changed["environment_placement"][0]["witness_points_mm"] = points(0.);
    report["environment_placement"][0]["witness_points_mm"] = points(5.);
    assert!(validate_step_report(&report, &changed).is_err());
    report["environment_placement"][0]["nearest_id"] = json!("case");
    assert!(check_publication(&mapping, &report).is_err());
    assert!(validate_step_report(&report, &input).is_err());
}
