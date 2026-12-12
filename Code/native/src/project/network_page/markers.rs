//! @brief 정확 주파수와 채널별 고정 마커가 원본 페이지 및 교환 열과 일치하는지 검증한다.

mod mapping;

use super::*;

/// @brief 단일 포트의 기준 임피던스와 선형 주파수 축을 명시해 복소 표본을 구성한다.
pub(super) fn single(values: &[Pair]) -> NetworkPage
{
    let count = values.len();
    let frequencies = (0..count).map(|index| 2e9 + index as f64 * 5e8).collect::<Vec<_>>();
    let samples = values.iter().map(|pair| json!([[pair]])).collect::<Vec<_>>();
    NetworkPage::decode(&json!({
        "schema":"rfad.network-data/0.1","parameter_kind":"S","unit":"1",
        "port_ids":[Uuid::from_u128(110)],"port_names":["P1"],"reference_planes":["x=5.0 mm"],
        "frequency_hz":frequencies,"values_ri":samples,"z0_ohm":vec![[[62.5,0.0]]; count],
        "sample_status":vec![[["valid"]]; count],"valid_mask":vec![[[true]]; count],
        "wave_definition":"power","phasor_convention":"exp(+j*omega*t)",
        "current_orientation":["into_dut"],"port_modes":["single_ended"],"sample_origin":vec!["computed"; count]
    })).unwrap()
}

/// @brief 436에 기록한 d5a8319d 실행의 다섯 복소 원문에서 두 마커의 기존 Windows CSV를 재현한다.
#[test]
fn five_samples_keep_the_approved_marker_export()
{
    let table = single(&[
        [-0.955073623687676, 0.2815947405425468],
        [-0.4287941676635575, 0.8980698219423989],
        [0.5482055401821292, 0.8173336484564686],
        [0.9597260988940737, -0.16596174805591585],
        [0.3687129507387003, -0.8921514666826202],
    ]);
    let (bytes, count) = table.export_marker_csv([0,0], vec![3.5e9,2.5e9,3.5e9]).unwrap();
    assert_eq!(count, 2);
    let csv = std::str::from_utf8(&bytes).unwrap();
    let rows = csv.lines().skip(1).collect::<Vec<_>>();
    assert_eq!(rows.len(), 2);
    for (row, frequency) in rows.iter().zip([2.5e9,3.5e9])
    {
        let fields = row.split(',').collect::<Vec<_>>();
        let marker = table.marker([0,0], frequency).unwrap();
        let point = &marker["point"];
        assert_eq!(fields[0].parse::<f64>().unwrap(), frequency);
        for (column, key) in [(1,"real"), (2,"imag"), (4,"magnitude_db"), (8,"group_delay_ns")]
        {
            assert_eq!(fields[column].parse::<f64>().unwrap(), point[key].as_f64().unwrap());
        }
        assert_eq!(&fields[10..], &["valid","62.5","0.0","62.5","0.0"]);
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    assert_eq!(crate::canonical::sha256(&bytes), "b7825ffa3532f8c13b3a323aa0cb13676f0fbf4c711f5d1364760589fcded5f7");
    for frequency in [2222222222.0, 2.5e9_f64.next_up()]
    {
        let missing = table.marker([0,0], frequency).unwrap();
        assert_eq!(missing["reason"], "frequency_missing");
        assert!(missing["point"].is_null());
        assert!(matches!(table.export_marker_csv([0,0], vec![2.5e9,frequency]), Err(Error::Conflict(_))));
    }
    assert!(matches!(table.export_marker_csv([0,0], Vec::new()), Err(Error::Schema(_))));
}

/// @brief 101점 중 두 번째 페이지 첫 행에 436의 실제 3.28 GHz 복소 행렬을 둔다.
fn two_ports() -> NetworkPage
{
    let mut values = vec![[[[0.2,0.0],[0.4,0.0]],[[0.3,0.0],[0.1,0.0]]];101];
    values[64] = [
        [[0.22577645827466564,-0.0483492510369731],[-0.9257112356080233,-0.2753508550223178]],
        [[-0.9257011686087172,-0.27524943091755144],[-0.17221028344934128,-0.1657808283446793]],
    ];
    let frequencies = (0..101).map(|index| 2e9 + index as f64 * 2e7).collect::<Vec<_>>();
    NetworkPage::decode(&json!({
        "schema":"rfad.network-data/0.1","parameter_kind":"S","unit":"1",
        "port_ids":[Uuid::from_u128(110),Uuid::from_u128(111)],"port_names":["P1","P2"],
        "reference_planes":["x=5.0 mm","x=25.0 mm"],"frequency_hz":frequencies,"values_ri":values,
        "z0_ohm":vec![[[50.0,0.0],[75.0,0.0]];101],"sample_status":vec![[["valid";2];2];101],
        "valid_mask":vec![[[true;2];2];101],"sample_origin":vec!["computed";101],
        "wave_definition":"power","phasor_convention":"exp(+j*omega*t)",
        "current_orientation":["into_dut","into_dut"],"port_modes":["single_ended","single_ended"]
    })).unwrap()
}

/// @brief 표본 64와 65를 오갈 때 선택한 채널의 군지연과 입출력 임피던스를 유지한다.
#[test]
fn page_boundary_marker_and_driven_port_agree()
{
    let table = two_ports();
    let first = table.page([0,0], 0, 64).unwrap();
    let next = table.page([0,0], 64, 64).unwrap();
    assert_eq!(first["next_offset"], 64);
    assert_eq!(first["samples"][63]["index"], 63);
    assert_eq!(next["samples"].as_array().unwrap().len(), 37);
    assert_eq!(next["samples"][36]["index"], 100);
    assert!(next["next_offset"].is_null());
    let marker = table.marker([0,0], 3.28e9).unwrap();
    assert_eq!(marker["point"], next["samples"][0]);
    assert_eq!(marker["point"]["real"], 0.22577645827466564);
    assert_eq!(marker["point"]["imag"], -0.0483492510369731);
    assert_eq!(table.page([0,0], 63, 2).unwrap()["samples"][1], marker["point"]);
    for (channel, value, z0) in [
        ([0,1], -0.9257112356080233, "50.0,0.0,75.0,0.0"),
        ([1,0], -0.9257011686087172, "75.0,0.0,50.0,0.0"),
    ]
    {
        let sample = table.marker(channel, 3.28e9).unwrap();
        assert_eq!(sample["point"]["real"], value);
        assert_eq!(table.page(channel, 64, 1).unwrap()["samples"][0], sample["point"]);
        let (csv, count) = table.export_marker_csv(channel, vec![3.28e9]).unwrap();
        assert_eq!(count, 1);
        assert!(std::str::from_utf8(&csv).unwrap().lines().nth(1).unwrap().ends_with(z0));
    }
    assert!(matches!(table.marker([2,0], 3.28e9), Err(Error::Schema(_))));
    assert!(matches!(table.page([0,0], 101, 1), Err(Error::Schema(_))));
}

/// @brief 마스크한 값은 기록 위치와 실패 원인을 남기고 영점이나 인접 선분으로 대체하지 않는다.
#[test]
fn masked_marker_keeps_the_status_and_empty_numeric_cells()
{
    let mut table = two_ports();
    table.valid_mask[64][0][1] = false;
    table.sample_status[64][0][1] = "singular".to_owned();
    let marker = table.marker([0,1], 3.28e9).unwrap();
    assert_eq!(marker["found"], true);
    assert_eq!(marker["point"]["valid"], false);
    assert_eq!(marker["point"]["status"], "singular");
    assert_eq!(marker["point"]["zero_magnitude"], false);
    assert!(marker["point"]["real"].is_null());
    let (csv, _) = table.export_marker_csv([0,1], vec![3.28e9]).unwrap();
    let fields = std::str::from_utf8(&csv).unwrap().lines().nth(1).unwrap().split(',').collect::<Vec<_>>();
    assert_eq!(&fields[1..5], &["","","",""]);
    assert_eq!(fields[10], "singular");
    assert!(matches!(table.export_csv(), Err(Error::Unsupported(_))));
    assert!(matches!(table.export_touchstone(), Err(Error::Unsupported(_))));
    assert_eq!(table.marker([1,0], 3.28e9).unwrap()["point"]["valid"], true);
}
