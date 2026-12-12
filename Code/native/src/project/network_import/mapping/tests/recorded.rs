//! @brief 436의 직접 열 대응과 프로젝트 급전 연결을 승인 원문 및 독립 개정에서 검증한다.

use super::*;
use crate::project::recorded_fixture::open_copy;
use std::path::PathBuf;

const ENVIRONMENT: &str = "TRACEWAVE_S40_MAPPING";

/// @brief 실수와 허수 순서가 뒤집힌 원문의 열 이름, 중복 거절 및 수정값을 대조한다.
#[test]
#[ignore = "436 측정 자료 직접 열 대응의 한글 경로와 원문이 필요합니다."]
fn recorded_s40_mapping_recovers_the_swapped_real_and_imaginary_columns()
{
    let base = PathBuf::from(std::env::var_os(ENVIRONMENT).unwrap());
    let file = SelectedNetworkFile::open(base.join("직접 입력/열 순서를 바꾼 원문.csv")).unwrap();
    assert_eq!(file.source(), (66, "31b4503e265b28f45deb91372fe996675ef602d5e4c8b6396d3c1a7e135177d0"));
    assert_eq!(file.desktop_csv_column_names(",").unwrap(), ["Frequency GHz", "S11 im", "S11 re"]);
    let root = tempfile::tempdir().unwrap();
    let project = project(root.path());
    let mut mapping = json!({"delimiter":",", "header":true, "frequency_column":0, "frequency_unit":"GHz",
        "parameter_kind":"S", "complex_format":"RI", "value_unit":"1", "port_count":1, "z0_ohm":[75],
        "ignored_columns":[], "pairs":[{"row":0, "column":0, "first_column":2, "second_column":2}]});
    for (second, valid) in [(2, false), (1, true)]
    {
        mapping["pairs"][0]["second_column"] = json!(second);
        let columns = SelectedCsvColumns::desktop_mapping(mapping.clone(), None);
        let review = project.review_selected_network_mapping(&file, NetworkFileFormat::Csv(&columns)).unwrap();
        if !valid
        {
            rejected(&review, "E_SCHEMA");
            continue;
        }
        let page = review.page([0, 0], 0, 2).unwrap();
        for (index, frequency, real, imag) in [(0, 2.8e9, -0.25, 0.125), (1, 3.4e9, 0.5, -0.375)]
        {
            let point = &page["samples"][index];
            assert_eq!(point["frequency_hz"].as_f64(), Some(frequency));
            assert_eq!(point["real"].as_f64(), Some(real));
            assert_eq!(point["imag"].as_f64(), Some(imag));
        }
    }
}

/// @brief 비대칭 전송 방향과 부분 급전 연결을 저장하고 다른 대응으로 이전 검토를 적용하지 못하게 한다.
#[test]
#[ignore = "436 기존 대응 편집 사본과 두 포트 CSV 및 조건 파일이 필요합니다."]
fn recorded_s40_mapping_links_a_saved_port_without_renumbering_other_channels()
{
    let root = tempfile::tempdir().unwrap();
    let base = PathBuf::from(std::env::var_os(ENVIRONMENT).unwrap()).join("기존 대응 편집");
    fs::create_dir(root.path().join("기존 대응 편집")).unwrap();
    let mut project = open_copy(ENVIRONMENT, root.path(), "기존 대응 편집/Rust",
        "307256249e21a692fc6d8552f436a96272f10e197591936b7de5acd55eb6aec5");
    let path = project.root.clone();
    let before = fs::read(path.join("state.json")).unwrap();
    let original = project.saved_revision();
    let document = project.read_revision(original).unwrap();
    let port = Uuid::from_u128(0x6e);
    assert_eq!(document["ports"][0]["id"], json!(port));
    let mut file = SelectedNetworkFile::open(base.join("현장 두 포트 복소 자료.csv")).unwrap();
    assert_eq!(file.source(), (18021, "720109b8f2718f43cfc643b074814f79796e073421dec073df0becef4e7637f9"));
    let sidecar = base.join("파일 열 대응.conditions.json");
    assert_eq!(crate::canonical::sha256(&fs::read(&sidecar).unwrap()),
        "a92c8956af33b95b5f55c697f14ce445af3844b212adc391d1c784a28586a2b7");
    let seed = SelectedCsvColumns::open(sidecar).unwrap();
    let first = project.review_selected_network_mapping(&file, NetworkFileFormat::Csv(&seed)).unwrap();
    let mut mapping = seed.description().1.clone();
    for (index, first, second) in [(1, 5, 6), (2, 3, 4)]
    {
        mapping["pairs"][index]["first_column"] = json!(first);
        mapping["pairs"][index]["second_column"] = json!(second);
    }
    let edited = SelectedCsvColumns::desktop_mapping(mapping.clone(), Some(&seed));
    let format = NetworkFileFormat::Csv(&edited);
    let planes = [None, Some("시료 접점에서 1 mm".to_owned())];
    for (ports, code) in [
        (vec![Some(port)], "E_SCHEMA"),
        (vec![Some(port), Some(port)], "E_CONFLICT"),
        (vec![None, Some(Uuid::nil())], "E_CONFLICT"),
    ]
    {
        file.set_port_mapping(Some(&ports), Some(&planes));
        rejected(&project.review_selected_network_mapping(&file, format).unwrap(), code);
    }
    let links = [None, Some(port)];
    file.set_port_mapping(Some(&links), Some(&planes[..1]));
    rejected(&project.review_selected_network_mapping(&file, format).unwrap(), "E_SCHEMA");
    file.set_port_mapping(Some(&links), Some(&planes));
    let review = project.review_selected_network_mapping(&file, format).unwrap();
    let descriptor = &review.preview()["descriptor"];
    assert_eq!(descriptor["sample_count"], 101);
    assert_eq!(descriptor["port_ids"][1], json!(port));
    assert_ne!(descriptor["port_ids"][0], json!(port));
    assert_eq!(descriptor["reference_planes"], json!(planes));
    assert_eq!(descriptor["z0_ohm"], json!([[50.0, 0.0], [75.0, 0.0]]));
    assert_eq!(review.interpretation()["mapping"], mapping);
    for (from, to) in [([0, 1], [1, 0]), ([1, 0], [0, 1])]
    {
        let old = first.page(from, 0, 101).unwrap();
        let new = review.page(to, 0, 101).unwrap();
        for index in 0..101
        {
            for key in ["frequency_hz", "real", "imag"]
            {
                assert_eq!(old["samples"][index][key], new["samples"][index][key]);
            }
        }
    }
    let command = Uuid::new_v4();
    file.set_port_mapping(None, None);
    assert!(matches!(project.apply_csv_review(&file, &edited, review.preview(), command), Err(Error::Conflict(_))));
    file.set_port_mapping(Some(&links), Some(&planes));
    assert!(matches!(project.apply_csv_review(&file, &seed, review.preview(), command), Err(Error::Conflict(_))));
    assert_eq!(fs::read(path.join("state.json")).unwrap(), before);
    let source = project.apply_csv_review(&file, &edited, review.preview(), command).unwrap();
    let revision = project.head();
    project.save(revision).unwrap();
    drop(project);

    let mut reopened = Project::open(&path).unwrap();
    let state = fs::read(path.join("state.json")).unwrap();
    assert_eq!(reopened.apply_csv_review(&file, &edited, review.preview(), command).unwrap(), source);
    assert_eq!(fs::read(path.join("state.json")).unwrap(), state);
    assert_eq!(reopened.saved_revision(), revision);
    assert_eq!(reopened.read_revision(original).unwrap(), document);
    assert_eq!(reopened.describe_result(&source).unwrap()["descriptor"], *descriptor);
    let id = serde_json::from_value(source["dataset_id"].clone()).unwrap();
    let bytes = reopened.read_network_artifact(revision, id, "dataset").unwrap();
    let dataset: Value = serde_json::from_slice(&bytes).unwrap();
    let provenance = &dataset["provenance"];
    assert_eq!(provenance["parser"]["mapping"], mapping);
    assert_eq!(provenance["explicit_declarations"], json!({"port_ids":links, "reference_planes":planes}));
    assert_eq!(provenance["original_conditions"]["reference_planes"], json!([null, null]));
    assert_eq!(reopened.read_network_artifact(revision, id, "raw").unwrap(), file.bytes());
}
