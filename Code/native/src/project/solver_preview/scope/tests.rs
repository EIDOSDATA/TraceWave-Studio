//! @brief 사용한 유전체와 도전 시트, 제외한 도체의 표시와 출처를 대조한다.

use super::*;

/// @brief 도체가 반복되어도 출처를 중복하지 않고 실제 시트 전도도와 유전체의 상대 유전율을 읽는다.
#[test]
fn resolved_sources_match_the_projected_materials()
{
    let plan = json!({
        "runtime_identity":{"openems_version":"0.37.0","csxcad_version":"0.7.0"},
        "model_report":{"conductor_model":"conducting_sheet","port_ids":["P1"]},
        "case":{"projection":{
            "property_sources":[
                {"conducting_sheet":{"material_id":"sheet","assignment":"geometry_material_ref"}},
                {"conducting_sheet":{"material_id":"sheet","assignment":"layer_material_id"}},
                {"material_id":"core"}
            ],
            "omitted_geometry_ids":["external"]
        }},
        "source_semantics":{
            "parameters":{
                "sigma":{"quantity":{"dimension":"conductivity","display_unit":"S/m","value_si":35000000.0,
                    "status":"user_entered","source_refs":["독립 PEC 형상","도전율 측정"]}},
                "er":{"quantity":{"dimension":"dimensionless","display_unit":"1","value_si":4.2,
                    "status":"source_default","source_refs":["공급사 유전율"]}}
            },
            "materials":[
                {"id":"sheet","name":"도전 시트","model":"isotropic_constant","source_refs":["독립 PEC 형상"],
                    "conductivity":{"parameter_id":"sigma"},"epsilon_r":{"source_refs":["도체 미사용 물성"]}},
                {"id":"excluded","name":"외부 물체","source_refs":["제외된 자료"]},
                {"id":"core","name":"유전체","model":"isotropic_constant_total_tan_delta","source_refs":["기판 원본"],
                    "epsilon_r":{"parameter_id":"er"},"tan_delta":{"value_si":0.002,"source_refs":["손실 측정"]},
                    "conductivity":{"value_si":0.0,"source_refs":["별도 전도도 미사용"]}}
            ]
        }
    });
    let original = plan.clone();
    let mut report = json!({"execution_estimate":{"plan_wall_limit_seconds":240}});
    add_scope(&mut report, &plan);
    let scope = &report["desktop_scope"];
    let materials = scope["materials"].as_array().unwrap();
    assert_eq!(materials.len(), 2);
    assert_eq!(materials[0]["id"], "sheet");
    assert_eq!(materials[0]["conductivity"]["value_si"], 35000000.0);
    assert_eq!(materials[0]["conductivity"]["parameter_id"], "sigma");
    assert_eq!(materials[0]["source_refs"], json!(["독립 PEC 형상","도전율 측정"]));
    assert_eq!(materials[1]["id"], "core");
    assert_eq!(materials[1]["epsilon_r"]["value_si"], 4.2);
    assert_eq!(materials[1]["source_refs"], json!(["기판 원본","공급사 유전율","손실 측정"]));
    assert_eq!(scope["runtime"], plan["runtime_identity"]);
    assert_eq!(scope["model_report"], plan["model_report"]);
    assert_eq!(report["execution_estimate"]["plan_wall_limit_seconds"], 240);
    assert_eq!(report["execution_estimate"]["excitation_wall_limit_seconds"],
        json!(crate::solver::PCB_EXCITATION_LIMIT_SECONDS));
    assert_eq!(plan, original);
}
