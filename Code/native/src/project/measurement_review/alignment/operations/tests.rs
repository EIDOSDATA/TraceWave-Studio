//! @brief 시안 47에서 포트 순열과 재정규화의 순서, 직접 표본과 보간 표본의 계보를 확인한다.

use super::*;

/// @brief 비대칭 2포트의 양축 대응과 입력·출력의 서로 다른 기준 임피던스를 갖는 합성 원본이다.
fn network() -> Value
{
    json!({
        "parameter_kind":"S","frequency_hz":[1e9,2e9],
        "port_ids":["00000000-0000-0000-0000-000000000001","00000000-0000-0000-0000-000000000002"],
        "port_names":["입력","출력"],"reference_planes":["입력면","출력면"],
        "port_modes":["single_ended","single_ended"],"current_orientation":["into_dut","into_dut"],
        "wave_definition":"power","phasor_convention":"exp(+j*omega*t)",
        "z0_ohm":vec![[[50.0,0.0],[75.0,0.0]];2],
        "values_ri":[
            [[[0.1,-0.05],[0.2,0.0]],[[0.4,0.0],[0.3,0.1]]],
            [[[0.2,0.0],[0.1,0.1]],[[0.2,0.2],[0.4,0.0]]]
        ],
        "valid_mask":vec![[[true,true],[true,true]];2],
        "sample_status":vec![[["valid","valid"],["valid","valid"]];2],
        "sample_origin":["measured","measured"],"provenance":{}
    })
}

/// @brief 표시 단위를 포함한 두 끝점과 표본 개수로 주파수를 입력한다.
fn range(count: usize) -> Value
{
    json!({
        "mode":"range","count":count,"start":{"text":"1","unit":"GHz","source_refs":[]},
        "stop":{"text":"2","unit":"GHz","source_refs":[]}
    })
}

/// @brief 1 MHz 간격의 원래 1001점에서 1068·1070 MHz를 이웃과 보간하지 않고 마스크와 함께 유지한다.
#[test]
fn exact_range_keeps_original_indices_and_masks() -> Result<()>
{
    let axis = (0..=1000).map(|index| 1e9 + f64::from(index) * 1e6).collect::<Vec<_>>();
    let target = normalize_frequencies(&range(1001), &json!(axis))?;
    assert_eq!(target, axis);
    let mut input = json!({
        "frequency_hz":axis,"port_ids":["P1"],"z0_ohm":null,
        "values_ri":vec![[[[0.125,-0.0625]]];1001],"valid_mask":vec![[[true]];1001],
        "sample_status":vec![[["valid"]];1001],"sample_origin":vec!["measured";1001]
    });
    input["values_ri"][68][0][0] = Value::Null;
    input["valid_mask"][68][0][0] = json!(false);
    input["sample_status"][68][0][0] = json!("missing");
    let original = input.clone();
    let lineage = interpolate(&mut input, &json!(target), &json!(1.0))?;
    assert_eq!(input, original);
    assert_eq!(lineage["samples"][68], json!([68,68,0.0]));
    assert_eq!(lineage["samples"][70], json!([70,70,0.0]));
    Ok(())
}

/// @brief 양축을 뒤집고 선형 RI와 Z0 재정규화를 어느 순서로 적용해도 새 보간점은 직접 실측이 아니다.
#[test]
fn renormalization_keeps_interpolation_origin_in_both_orders() -> Result<()>
{
    let source = network();
    let permute = json!({"kind":"permute_ports","order":[1,0]});
    let linear = json!({"kind":"linear_ri","frequencies":range(3),
        "max_gap":{"text":"1","unit":"GHz","source_refs":[]}});
    let renormalize = json!({"kind":"renormalize","references":[
        {"text":"0.040","unit":"kohm","source_refs":[]},{"text":"65","unit":"ohm","source_refs":[]}
    ]});
    let mut permuted = source.clone();
    super::permute(&mut permuted, &permute["order"])?;
    assert_eq!(permuted["values_ri"][0][0][1], json!([0.4,0.0]));
    assert_eq!(permuted["z0_ohm"][0], json!([[75.0,0.0],[50.0,0.0]]));
    for (first, second, linear_index, diagnostics) in [
        (&linear,&renormalize,1_usize,3_usize), (&renormalize,&linear,2_usize,2_usize)
    ]
    {
        let input = json!({"schema":"rfad.measurement-alignment-input/0.1","operations":[permute,first,second],
            "reason":"정렬 순서별 출처 확인","source_refs":["합성 원본"]});
        let normalized = normalize(&input, &source)?;
        let result = run(&source, &normalized, &json!({}))?;
        let aligned = &result["dataset"];
        assert_eq!(aligned["port_names"], json!(["출력","입력"]));
        assert_eq!(aligned["reference_planes"], json!(["출력면","입력면"]));
        assert_eq!(aligned["z0_ohm"][1], json!([[40.0,0.0],[65.0,0.0]]));
        assert_eq!(aligned["sample_origin"], json!(["derived","interpolated","derived"]));
        assert_eq!(result["lineage"][linear_index]["samples"][1], json!([0,1,0.5]));
        assert_eq!(result["lineage"][linear_index]["uncertainty_propagation"], "not_performed");
        let rows = result["diagnostics"].as_array().unwrap();
        assert_eq!(rows.len(), diagnostics);
        assert!(rows.iter().all(|row| row["status"] == "valid"));
    }
    assert_eq!(source, network());
    Ok(())
}

/// @brief 최대 간격 초과, 반대쪽 포트의 무효값과 외삽을 거절하며 실패한 원본을 유지한다.
#[test]
fn interpolation_does_not_skip_a_missing_matrix_entry_or_extrapolate()
{
    let mut source = network();
    let target = json!([1.5e9]);
    assert!(matches!(interpolate(&mut source, &target, &json!(999_999_999.0)), Err(Error::Conflict(_))));
    assert!(matches!(interpolate(&mut source, &json!([2.1e9]), &json!(1e9)), Err(Error::Unsupported(_))));
    source["valid_mask"][1][0][1] = json!(false);
    source["sample_status"][1][0][1] = json!("missing");
    let before = source.clone();
    assert!(matches!(interpolate(&mut source, &target, &json!(1e9)), Err(Error::Conflict(_))));
    assert_eq!(source, before);
}
