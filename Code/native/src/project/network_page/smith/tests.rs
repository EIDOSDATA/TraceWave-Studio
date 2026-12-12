//! @brief 선택 포트, 주파수별 기준 저항과 정규값의 수치 한계를 작은 독립 행렬에서 확인한다.

use super::{NetworkPage, Pair, smith_pair};
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 2 GHz부터 20 MHz 간격인 두 포트 자료에서 P1과 P2의 대각 성분을 다르게 둔다.
fn network(count: usize, gamma: Pair, resistance: f64) -> NetworkPage
{
    let frequencies = (0..count).map(|index| 2e9 + 20e6 * index as f64).collect::<Vec<_>>();
    let samples = vec![json!([[[0.5,0.0],[0.0,0.0]],[[0.0,0.0],gamma]]); count];
    let data = json!({
        "schema":"rfad.network-data/0.1","parameter_kind":"S","unit":"1","frequency_hz":frequencies,
        "port_ids":[Uuid::from_u128(1),Uuid::from_u128(2)],"port_names":["P1","P2"],
        "reference_planes":["x=5.0 mm","x=25.0 mm"],"wave_definition":"power","phasor_convention":"exp(+j*omega*t)",
        "port_modes":["single_ended","single_ended"],"current_orientation":["into_dut","into_dut"],
        "values_ri":samples,"valid_mask":vec![[[true; 2]; 2]; count],
        "sample_status":vec![[["valid"; 2]; 2]; count],"sample_origin":vec!["derived"; count],
        "z0_ohm":vec![[[50.0,0.0],[resistance,0.0]]; count]
    });
    NetworkPage::decode(&data).unwrap()
}

/// @brief 작은 실수부와 큰 허수부에 각각 상대 오차를 적용한다.
fn check_pair(actual: &Value, expected: Pair)
{
    for (index, target) in expected.into_iter().enumerate()
    {
        let value = actual[index].as_f64().unwrap();
        assert!((value - target).abs() <= target.abs() * 1e-13, "{value} / {target}");
    }
}

/// @brief 정확한 극점과 정규값이 유한하지만 단위 변환 범위를 넘는 경우를 구분한다.
#[test]
fn smith_distinguishes_exact_poles_from_extreme_finite_impedance()
{
    assert_eq!(smith_pair([2.0, 0.0], [0.0, 0.0], |value| value * 50.0), ((None, "infinite"), (None, "infinite")));
    assert_eq!(smith_pair([0.0, 0.0], [2.0, 0.0], |value| value / 50.0),
        ((Some([0.0, 0.0]), "finite"), (Some([0.0, 0.0]), "finite")));
    let (normalized, scaled) = smith_pair([2.0, 0.0], [0.0, 1e-307], |value| value * 50.0);
    assert_eq!(normalized.1, "finite");
    assert_eq!(scaled, (None, "nonfinite"));
}

/// @brief 단락 근방의 정규 어드미턴스가 범위를 넘더라도 75 Ω로 환산한 실제 수량과 허수부 부호를 보존한다.
#[test]
fn finite_admittance_survives_overflow_of_the_normalized_value()
{
    for imaginary in [1e-308, -1e-308]
    {
        let table = network(1, [-1.0, imaginary], 75.0);
        let page = table.smith(1, "admittance", 0, 1).unwrap();
        let point = &page["points"][0];
        assert_eq!(point["gamma_ri"], json!([-1.0,imaginary]));
        assert_eq!(point["normalized_admittance_state"], "nonfinite");
        assert!(point["normalized_admittance_ri"].is_null());
        assert_eq!(point["admittance_state"], "finite");
        check_pair(&point["input_admittance_siemens_ri"], [-1.0 / 75.0, -2.0 / (75.0 * imaginary)]);
        assert_eq!(point["projection_status"], "nonfinite_projection");
        assert_eq!(point["reasons"], json!(["nonfinite_projection"]));
    }
}

/// @brief 개방 근방의 작은 기준 저항과 정확히 개방된 표본에서 실제 임피던스 상태를 구분한다.
#[test]
fn finite_impedance_near_an_open_port_is_distinct_from_the_pole()
{
    let mut table = network(2, [1.0, 1e-308], 0.5);
    table.values_ri[1][1][1] = Some([1.0, 0.0]);
    let page = table.smith(1, "impedance", 0, 2).unwrap();
    let near = &page["points"][0];
    assert_eq!(near["normalized_impedance_state"], "nonfinite");
    assert_eq!(near["impedance_state"], "finite");
    check_pair(&near["input_impedance_ohm_ri"], [-0.5, 1e308]);
    let open = &page["points"][1];
    assert_eq!(open["impedance_state"], "infinite");
    assert_eq!(open["normalized_impedance_state"], "infinite");
    assert!(open["input_impedance_ohm_ri"].is_null());
    check_pair(&open["input_admittance_siemens_ri"], [0.0, 0.0]);
}

/// @brief 두 격자와 64점 경계를 왕복해도 P2의 반사계수와 개별 주파수의 기준 저항을 유지한다.
#[test]
fn page_boundary_and_chart_switch_keep_the_selected_diagonal_and_reference()
{
    let mut table = network(101, [0.125, -0.25], 75.0);
    table.z0_ohm.as_mut().unwrap()[64][1] = Some([87.5, 0.0]);
    let first = table.smith(1, "impedance", 0, 64).unwrap();
    assert_eq!(first["next_offset"], 64);
    assert_eq!(first["total"], 101);
    assert_eq!(first["channel"], json!({"row":1,"column":1}));
    let last = table.smith(1, "admittance", 64, 64).unwrap();
    assert_eq!(last["points"].as_array().unwrap().len(), 37);
    assert!(last["next_offset"].is_null());
    assert_eq!(last["points"][0]["frequency_hz"], 3.28e9);
    assert_eq!(last["points"][36]["frequency_hz"], 4e9);
    for (point, resistance) in [(&first["points"][0], 75.0), (&last["points"][0], 87.5), (&last["points"][1], 75.0)]
    {
        assert_eq!(point["gamma_ri"], json!([0.125,-0.25]));
        assert_eq!(point["z0_ohm"], json!([resistance,0.0]));
        check_pair(&point["input_impedance_ohm_ri"], [59.0 * resistance / 53.0, -32.0 * resistance / 53.0]);
        check_pair(&point["input_admittance_siemens_ri"], [59.0 / (85.0 * resistance), 32.0 / (85.0 * resistance)]);
    }
    assert_eq!(table.smith(1, "impedance", 64, 64).unwrap()["points"], last["points"]);
    assert_eq!(table.smith(1, "impedance", 0, 64).unwrap(), first);
}

/// @brief 다른 포트의 정합 기준이 미정이거나 선택 표본이 가려졌을 때 수량을 임의로 복원하지 않는다.
#[test]
fn unavailable_reference_and_masked_sample_remain_unprojected()
{
    let mut table = network(2, [0.125, -0.25], 75.0);
    table.z0_ohm.as_mut().unwrap()[0][0] = None;
    table.valid_mask[1][1][1] = false;
    table.sample_status[1][1][1] = "missing".to_owned();
    table.values_ri[1][1][1] = None;
    let page = table.smith(1, "admittance", 0, 2).unwrap();
    for (index, reason) in ["real_positive_z0_required", "masked_sample"].into_iter().enumerate()
    {
        let point = &page["points"][index];
        assert_eq!(point["smith_valid"], false);
        assert_eq!(point["reasons"], json!([reason]));
        assert_eq!(point["projection_status"], "unavailable");
        assert!(point["input_admittance_siemens_ri"].is_null());
        assert!(point["input_impedance_ohm_ri"].is_null());
    }
}
