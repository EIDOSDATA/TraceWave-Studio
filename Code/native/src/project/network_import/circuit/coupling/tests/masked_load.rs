//! @brief 원본의 무효 상태와 유효한 Z를 변환하는 중 새로 생긴 오류를 구분한다.

use super::*;

/// @brief 값을 보유한 무효 표본도 재계산하지 않고 변환 자료와 최종 진단에 원래 원인을 남긴다.
#[test]
fn original_masks_reach_converted_load_and_coupled_s11()
{
    let definition = circuit();
    for kind in ["S", "Z"]
    {
        for reason in ["missing", "singular", "ill_conditioned", "unsupported", "outside_validity", "nonfinite"]
        {
            let mut source = load();
            if kind == "Z"
            {
                source["parameter_kind"] = json!("Z");
                source["unit"] = json!("ohm");
            }
            source["values_ri"][2][0][0] = json!([-50.0,0.0]);
            source["sample_status"][2][0][0] = json!(reason);
            let result = couple(&source, &definition, &circuit_engine()).expect("한 무효 표본은 나머지 결합을 막지 않습니다.");
            let diagnostic = &result.diagnostics[2];
            assert_eq!(diagnostic["status"], reason);
            assert_eq!(diagnostic["elements"], json!([]));
            assert!(diagnostic["power_budget"].is_null());
            assert_eq!(result.dataset["sample_status"][2][0][0], reason);
            assert_eq!(result.dataset["valid_mask"][2][0][0], false);
            assert!(result.dataset["values_ri"][2][0][0].is_null());
            assert_eq!(result.dataset["valid_mask"][1][0][0], true);
            assert_eq!(result.dataset["valid_mask"][3][0][0], true);
            if kind == "Z"
            {
                let converted = result.converted_load.as_ref().expect("변환된 S 부하가 필요합니다.");
                assert_eq!(converted["sample_status"][2][0][0], reason);
                assert_eq!(converted["valid_mask"][2][0][0], false);
                assert!(converted["values_ri"][2][0][0].is_null());
                let conversion = &diagnostic["load_conversion"];
                assert_eq!(conversion["status"], reason);
                assert!(conversion["condition_number"].is_null());
                assert!(conversion["relative_residual"].is_null());
            }
        }
    }
}

/// @brief 유효한 Z가 -Z0와 일치하거나 근접할 때 새 변환 오류를 미기록 표본과 구별한다.
#[test]
fn valid_z_distinguishes_new_singularities_from_missing_samples()
{
    let mut source = load();
    source["parameter_kind"] = json!("Z");
    source["unit"] = json!("ohm");
    source["frequency_hz"] = json!([0.0,2e9,2.5e9,3e9]);
    source["values_ri"] = json!([[[[25.0,0.0]]],[[[-50.0,0.0]]],[[[-49.9999999999999,0.0]]],[[null]]]);
    source["valid_mask"] = json!([[[true]],[[true]],[[true]],[[false]]]);
    source["sample_status"] = json!([[["valid"]],[["valid"]],[["valid"]],[["missing"]]]);
    let result = couple(&source, &circuit(), &circuit_engine()).expect("Z 변환의 표본별 진단이 필요합니다.");
    let converted = result.converted_load.as_ref().expect("Z 부하를 변환해야 합니다.");
    let expected = json!([[["valid"]],[["singular"]],[["ill_conditioned"]],[["missing"]]]);
    assert_eq!(converted["sample_status"], expected);
    assert_eq!(result.dataset["sample_status"], expected);
    assert_eq!(converted["values_ri"][0][0][0], json!([0.0,0.0]));
    for index in 1..4
    {
        let row = &result.diagnostics[index];
        assert_eq!(row["load_conversion"]["status"], expected[index][0][0]);
        assert_eq!(row["status"], expected[index][0][0]);
        assert!(row["power_budget"].is_null());
    }
}
