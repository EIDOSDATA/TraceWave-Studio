//! @brief 시안 29의 고정 1포트 부하, 외부 정합망과 결합 진단을 검증한다.

use super::*;

mod fixed_load;
mod masked_load;

/// @brief 검증 기록 436의 직렬 저항, 병렬 인덕터와 미실장 커패시터를 표시 단위로 입력한다.
fn circuit() -> Value
{
    let input = json!({
        "schema":DEFINITION_SCHEMA,"em_scope":"outside_em","name":"외부 정합망",
        "input_reference_plane":"회로 입력","load_reference_plane":"부하",
        "source_refs":["정합망 초안"],"assumptions":["이상 소자"],
        "elements":[
            {
                "id":"00000000-0000-0000-0000-000000000001","name":"R1",
                "connection":"series","kind":"R","state":"connected","source_refs":["회로도"],
                "value":{"text":"0.075","unit":"kohm","source_refs":["사용자 지정"]}
            },
            {
                "id":"00000000-0000-0000-0000-000000000002","name":"L1",
                "connection":"shunt","kind":"L","state":"connected","source_refs":[],
                "value":{"text":"27","unit":"nH","source_refs":[]}
            },
            {
                "id":"00000000-0000-0000-0000-000000000003","name":"C1",
                "connection":"shunt","kind":"C","state":"dnp","source_refs":[],
                "value":{"text":"","unit":"pF","source_refs":["값 미정"]}
            }
        ]
    });
    normalize_definition(&input).map_err(problem_error).expect("미실장 소자는 값이 미정이어도 정의할 수 있습니다.")
}

/// @brief DC와 1 GHz에 서로 다른 실수 기준 임피던스를 지정한 합성 S 부하를 만든다.
fn load() -> Value
{
    json!({
        "schema":"rfad.network-data/0.1","parameter_kind":"S","unit":"1",
        "port_ids":["00000000-0000-0000-0000-000000000004"],"port_names":["입력"],
        "reference_planes":["부하"],"wave_definition":"power","port_modes":["single_ended"],
        "current_orientation":["into_dut"],"phasor_convention":"exp(+j*omega*t)",
        "frequency_hz":[0.0,1e9,1.5e9,2e9],
        "values_ri":[[[[0.0,0.0]]],[[[0.2,-0.1]]],[[null]],[[[1.2,0.0]]]],
        "valid_mask":[[[true]],[[true]],[[false]],[[true]]],
        "sample_status":[[["valid"]],[["valid"]],[["missing"]],[["valid"]]],
        "z0_ohm":[[[25.0,0.0]],[[50.0,0.0]],[[50.0,0.0]],[[50.0,0.0]]],
        "sample_origin":["derived","derived","derived","derived"],
        "conditions":null,"source_refs":["합성 시험 부하"],"provenance":{}
    })
}

/// @brief 검증 기록에 표시한 소수 자릿수를 고려해 복소 성분과 전력 비율을 비교한다.
fn near(value: &Value, expected: f64, tolerance: f64)
{
    let actual = value.as_f64().expect("비교할 수치가 필요합니다.");
    assert!((actual - expected).abs() <= tolerance, "기댓값 {expected}, 계산값 {actual}");
}

/// @brief 주파수별 기준 임피던스와 소자 순서, 부하 수용·반사·소산 전력과 원래 수량을 확인한다.
#[test]
fn mixed_rlc_preserves_planes_quantities_and_power_budget()
{
    let source = load();
    let definition = circuit();
    let result = couple(&source, &definition, &circuit_engine()).expect("외부 회로의 결합에 실패했습니다.");
    let data = &result.dataset;
    assert!(result.converted_load.is_none());
    assert_eq!(data["reference_planes"], json!(["회로 입력"]));
    assert_eq!(data["z0_ohm"], source["z0_ohm"]);
    let provenance = &data["provenance"];
    assert_eq!(provenance["matching_conditions"]["load_reference_plane"], "부하");
    assert_eq!(provenance["matching_conditions"]["source_hash"], canonical_hash(&source).unwrap());
    assert_eq!(provenance["network_operations"][0]["options"]["definition"], definition);
    assert_eq!(definition["elements"][0]["value"]["value_si"], 75.0);
    assert_eq!(definition["elements"][0]["value"]["display_unit"], "kohm");
    assert_eq!(definition["elements"][2]["value"]["status"], "missing");

    let dc = &result.diagnostics[0];
    assert_eq!(dc["elements"][0]["status"], "open");
    assert_eq!(dc["elements"][1]["status"], "short");
    near(&data["values_ri"][0][0][0][0], 0.5, 1e-12);
    near(&dc["power_budget"]["after_load_fraction"], 0.0, 1e-12);
    near(&dc["power_budget"]["after_reflected_fraction"], 0.25, 1e-12);
    near(&dc["power_budget"]["ideal_circuit_loss_fraction"], 0.75, 1e-12);

    let budget = &result.diagnostics[1]["power_budget"];
    near(&data["values_ri"][1][0][0][0], 0.4967157644, 1e-10);
    near(&data["values_ri"][1][0][0][1], 0.0440924465, 1e-10);
    near(&budget["after_load_fraction"], 0.36847056, 1e-8);
    near(&budget["after_reflected_fraction"], 0.24867069, 1e-8);
    near(&budget["ideal_circuit_loss_fraction"], 0.38285875, 1e-8);
    assert_eq!(result.diagnostics[2]["status"], "missing");
    assert!(result.diagnostics[2]["power_budget"].is_null());
    assert_eq!(result.diagnostics[3]["status"], "valid");
    assert_eq!(result.diagnostics[3]["power_budget"]["status"], "active_or_unresolved");
    assert!(result.diagnostics[3]["power_budget"]["after_load_fraction"].is_null());
}

/// @brief 시간 부호와 부하를 함께 켤레로 바꿀 때 전력은 같고 결합 허수부만 반전된다.
#[test]
fn negative_time_sign_conjugates_the_coupled_response()
{
    let mut source = load();
    source["phasor_convention"] = json!("exp(-j*omega*t)");
    source["values_ri"][1][0][0] = json!([0.2,0.1]);
    let (dataset, rows) = calculate_sweep_network(&source, &circuit()).expect("음의 시간 규약을 지원해야 합니다.");
    near(&dataset["values_ri"][1][0][0][0], 0.4967157644, 1e-10);
    near(&dataset["values_ri"][1][0][0][1], -0.0440924465, 1e-10);
    near(&rows[1]["power_budget"]["after_load_fraction"], 0.36847056, 1e-8);
}

/// @brief 연결값 미정과 기준면 불일치 및 미정 시간 규약을 임의의 기본값으로 계산하지 않는다.
#[test]
fn unresolved_inputs_stop_coupling()
{
    let mut source = load();
    let mut definition = circuit();
    definition["elements"][2]["state"] = json!("connected");
    assert!(matches!(calculate_sweep_network(&source, &definition), Err(Error::Conflict(_))));
    definition["elements"][2]["state"] = json!("dnp");
    source["reference_planes"][0] = json!("다른 기준면");
    assert!(matches!(calculate_sweep_network(&source, &definition), Err(Error::Conflict(_))));
    source["reference_planes"][0] = json!("부하");
    source["phasor_convention"] = json!("unknown");
    assert!(matches!(calculate_sweep_network(&source, &definition), Err(Error::Unsupported(_))));
}
