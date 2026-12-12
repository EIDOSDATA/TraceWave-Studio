//! @brief 머리글이 같은 채널도 포트 행과 열 번호로 구별하고 대응 중복을 거절한다.

use super::*;

/// @brief 허수 열 다음에 실수 열을 적고 행렬의 대응 목록은 파일의 역순으로 배치한다.
fn matrix(base: &Path, ports: usize) -> (SelectedNetworkFile, Value)
{
    let mut names = vec!["주파수".to_owned()];
    let mut fields = vec!["2.4".to_owned()];
    let mut pairs = Vec::new();
    for row in 0..ports
    {
        for column in 0..ports
        {
            let label = format!("S{}{}", row + 1, column + 1);
            let n = row * ports + column + 1;
            names.extend([format!("{label} im"), format!("{label} re")]);
            fields.extend([format!("-{n}"), n.to_string()]);
            pairs.push(json!({"row":row, "column":column, "first_column":2*n, "second_column":2*n-1}));
        }
    }
    pairs.reverse();
    let mapping = json!({"delimiter":",", "header":true, "frequency_column":0, "frequency_unit":"GHz",
        "parameter_kind":"S", "complex_format":"RI", "value_unit":"1", "port_count":ports,
        "pairs":pairs, "ignored_columns":[], "z0_ohm":null});
    let text = format!("{}\r\n{}\r\n", names.join(","), fields.join(","));
    (selected(base, "측정.csv", &text), mapping)
}

/// @brief 세 포트와 최대 열두 포트에서 전체 비대칭 복소 채널을 검토하고 첫 채널과 대조한다.
#[test]
fn all_channels_follow_coordinates_even_when_headers_repeat()
{
    let root = tempfile::tempdir().unwrap();
    let project = project(root.path());
    let state = fs::read(project.root.join("state.json")).unwrap();
    for ports in [3, SelectedCsvColumns::MAX_PORTS]
    {
        let (file, mapping) = matrix(root.path(), ports);
        let columns = SelectedCsvColumns::desktop_mapping(mapping.clone(), None);
        let review = project.review_selected_network_mapping(&file, NetworkFileFormat::Csv(&columns)).unwrap();
        assert_eq!(review.preview()["can_apply"], true, "{}", review.preview());
        assert_eq!(review.preview(), &project.preview_csv_file(&file, &columns).unwrap());
        assert_eq!(review.interpretation()["mapping"], mapping);
        assert_eq!(review.page([0, 0], 0, 201).unwrap(), review.preview()["page"]);
        let labels = file.desktop_csv_column_names(",").unwrap();
        if ports == 12
        {
            assert_eq!(labels.len(), 289);
            assert_eq!(labels[21], "S111 im");
            assert_eq!(labels[241], "S111 im");
        }
        for row in 0..ports
        {
            for column in 0..ports
            {
                let page = review.page([row, column], 0, 1).unwrap();
                let sample = &page["samples"][0];
                let n = (row * ports + column + 1) as f64;
                assert_eq!(sample["real"].as_f64(), Some(n));
                assert_eq!(sample["imag"].as_f64(), Some(-n));
            }
        }
        assert!(matches!(review.page([0, ports], 0, 1), Err(Error::Schema(_))));
        assert!(matches!(review.page([ports, 0], 0, 1), Err(Error::Schema(_))));
        assert!(matches!(review.page([0, 0], 1, 1), Err(Error::Schema(_))));
        assert!(matches!(review.page([0, 0], 0, 202), Err(Error::Resource(_))));
    }
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
}

/// @brief 열 재사용과 행렬 좌표 중복, 미지정 원소 및 포트 수와 기준 저항의 불일치를 거절한다.
#[test]
fn invalid_pairings_cannot_supply_a_preview_channel()
{
    let root = tempfile::tempdir().unwrap();
    let project = project(root.path());
    let (file, mapping) = matrix(root.path(), 3);
    let state = fs::read(project.root.join("state.json")).unwrap();
    for (path, value, code) in [
        ("/pairs/0/second_column", json!(18), "E_SCHEMA"),
        ("/pairs/0/first_column", json!(0), "E_SCHEMA"),
        ("/pairs/0/first_column", json!(16), "E_SCHEMA"),
        ("/pairs/0/column", json!(1), "E_SCHEMA"),
        ("/pairs/0/row", json!(3), "E_SCHEMA"),
        ("/ignored_columns", json!([18]), "E_SCHEMA"),
        ("/z0_ohm", json!([50, 75]), "E_SCHEMA"),
        ("/port_count", json!(4), "E_SCHEMA"),
        ("/port_count", json!(0), "E_RESOURCE"),
        ("/port_count", json!(13), "E_RESOURCE"),
    ]
    {
        let mut invalid = mapping.clone();
        *invalid.pointer_mut(path).unwrap() = value;
        let columns = SelectedCsvColumns::desktop_mapping(invalid, None);
        let review = project.review_selected_network_mapping(&file, NetworkFileFormat::Csv(&columns)).unwrap();
        rejected(&review, code);
    }
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
}

/// @brief MA와 DB의 두 번째 열을 도 단위 위상으로 읽고 열 이름에서 의미를 추정하지 않는다.
#[test]
fn explicit_phase_and_magnitude_columns_preserve_direction()
{
    let root = tempfile::tempdir().unwrap();
    let project = project(root.path());
    let (_, mut mapping) = matrix(root.path(), 1);
    for (format, row, expected) in [("MA", "2.4,-90,0.5", -0.5), ("DB", "2.4,90,-20", 0.1)]
    {
        let file = selected(root.path(), "크기와 위상.csv", &format!("주파수,각도,크기\n{row}\n"));
        mapping["complex_format"] = json!(format);
        let columns = SelectedCsvColumns::desktop_mapping(mapping.clone(), None);
        let review = project.review_selected_network_mapping(&file, NetworkFileFormat::Csv(&columns)).unwrap();
        assert_eq!(review.interpretation()["phase_unit"], "deg");
        let sample = &review.page([0, 0], 0, 1).unwrap()["samples"][0];
        assert!(sample["real"].as_f64().unwrap().abs() < 1e-15);
        assert!((sample["imag"].as_f64().unwrap() - expected).abs() < 1e-15);
    }
}
