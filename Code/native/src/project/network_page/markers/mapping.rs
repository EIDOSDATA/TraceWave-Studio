//! @brief 다자리 포트 번호의 복소 CSV를 열 이름과 독립적인 대응표로 검증한다.

use super::*;

/// @brief 12포트의 144개 행렬 원소를 처음부터 끝까지 한 번씩 출력하고 모든 복소 열을 대응한다.
#[test]
fn twelve_port_csv_keeps_every_directed_channel_in_the_mapping()
{
    let count = 12;
    let ids = (1..=count).map(|id| Uuid::from_u128(id as u128)).collect::<Vec<_>>();
    let names = (1..=count).map(|id| format!("P{id}")).collect::<Vec<_>>();
    let matrix = (0..count).map(|row|
    {
        (0..count).map(|column|
        {
            let value = (1 + row * count + column) as f64 / 256.0;
            [value,-value]
        }).collect::<Vec<_>>()
    }).collect::<Vec<_>>();
    let page = NetworkPage::decode(&json!({
        "schema":"rfad.network-data/0.1","parameter_kind":"S","unit":"1",
        "port_ids":ids,"port_names":names,"reference_planes":vec!["각 단자";count],
        "frequency_hz":[2.5e9],"values_ri":[matrix],"z0_ohm":[vec![[50.0,0.0];count]],
        "sample_status":[vec![vec!["valid";count];count]],"valid_mask":[vec![vec![true;count];count]],
        "sample_origin":["computed"],"wave_definition":"power","phasor_convention":"exp(+j*omega*t)",
        "current_orientation":vec!["into_dut";count],"port_modes":vec!["single_ended";count]
    })).unwrap();
    let (csv, mapping) = page.export_csv().unwrap();
    let csv = std::str::from_utf8(&csv).unwrap();
    let mut lines = csv.lines();
    let header = lines.next().unwrap();
    let data = lines.next().unwrap().split(',').map(|cell| cell.parse::<f64>().unwrap()).collect::<Vec<_>>();
    assert!(lines.next().is_none());
    assert_eq!(header.split(',').count(), 289);
    assert_eq!(data.len(), 289);
    assert_eq!(data[0], 2.5e9);
    let pairs = mapping["pairs"].as_array().unwrap();
    assert_eq!(pairs.len(), count * count);
    let mut used = BTreeSet::new();
    for (index, pair) in pairs.iter().enumerate()
    {
        let (row, column) = (index / count, index % count);
        assert_eq!(pair["row"], row);
        assert_eq!(pair["column"], column);
        let first = pair["first_column"].as_u64().unwrap() as usize;
        let second = pair["second_column"].as_u64().unwrap() as usize;
        assert!(used.insert(first) && used.insert(second));
        assert_eq!([data[first],data[second]], matrix[row][column]);
    }
    assert_eq!(used, (1..289).collect::<BTreeSet<usize>>());
    for channel in [[0,10],[10,0]]
    {
        let [row, column] = channel;
        let marker = page.marker(channel, 2.5e9).unwrap();
        assert_eq!(marker["point"]["real"], matrix[row][column][0]);
        assert_eq!(marker["point"]["imag"], matrix[row][column][1]);
    }
}
