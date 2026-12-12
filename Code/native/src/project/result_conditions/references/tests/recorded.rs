//! @brief 현재 저장 급전과 과거 실행 및 등록한 결과의 원래 기준을 포트 ID로 대조한다.

use super::comparison;
use crate::project::network_page::NetworkPage;
use crate::project::recorded_fixture::open_copy;
use serde_json::{Value, json};
use std::fs;
use uuid::Uuid;

/// @brief 저장 급전에서 사용자가 변경한 저항과 유효 주파수의 원래 출처를 확인한다.
fn check_port(port: &Value)
{
    assert_eq!(port["reference_plane"], "P2 검수 기준면 x=25 mm");
    let fields = port["fields"].as_array().unwrap();
    for (key, expected) in [
        ("resistance", "82.5"),
        ("validity_hz.min", "1.25"),
        ("validity_hz.max", "3.75"),
    ]
    {
        let path = format!("{key}.value");
        let field = fields.iter().find(|field| field["key"] == path).unwrap();
        assert_eq!(field["value"], expected);
        assert_eq!(port["sources"][key], json!(["독립 PEC 형상 대조"]));
    }
}

/// @brief P2의 현재 82.5 Ω가 과거 두 결과의 75 Ω 또는 그 기준면을 대체하지 않는지 확인한다.
#[test]
#[ignore = "436의 급전 출처와 결과 분리 사본 두 개가 필요합니다."]
fn saved_port_keeps_its_sources_separate_from_both_historical_references()
{
    let root = tempfile::tempdir().unwrap();
    let run = "12e00b22-78e8-4b0b-ac1d-feca91953c47".parse::<Uuid>().unwrap();
    let port_id = json!(Uuid::from_u128(111));
    for name in ["두 포트", "Rust"]
    {
        let project = open_copy("TRACEWAVE_S11_REFERENCE", root.path(), name,
            "031290318b2b86a98f78a18608b1f60837c78e3a46265d6324b790399a277bbf");
        let state = fs::read(project.root.join("state.json")).unwrap();
        let current = project.saved_revision();
        let saved = project.desktop_saved_ports(current).unwrap();
        let port = saved["ports"].as_array().unwrap().iter().find(|row| row["id"] == port_id).unwrap();
        check_port(port);
        let calculation = json!({"kind":"solver", "artifact_id":run});
        let library = json!({
            "kind":"network", "dataset_id":"c3fedd12-5bc9-508b-b728-43781921e3fd",
            "revision_id":current, "snapshot_id":null
        });
        for source in [&calculation, &library]
        {
            let detail = project.describe_result(source).unwrap();
            let report = project.desktop_analysis_conditions(source, &detail["pin"]).unwrap();
            let index = report["port_ids"].as_array().unwrap().iter().position(|id| id == &port_id).unwrap();
            assert_eq!(report["input_revision"], "1a3c9963-8fa1-4dd2-b315-f84e17d1fbe1");
            assert_eq!(report["input_matches_current"], false);
            assert_eq!(report["reference_planes"][index], "x=25.0 mm");
            assert_eq!(report["z0_ohm"][index], json!([75.0, 0.0]));
            assert_eq!(report["z0_frequency_dependent"], false);
        }

        let original = project.openems_network(run).unwrap();
        let mut partial = original.clone();
        let index = partial["port_ids"].as_array().unwrap().iter().position(|id| id == &port_id).unwrap();
        partial["reference_planes"][index] = Value::Null;
        partial["z0_ohm"][100][index] = Value::Null;
        NetworkPage::decode(&partial).unwrap();
        for field in ["reference_planes", "z0_ohm"]
        {
            assert_eq!(comparison(&partial, &partial, field)["difference"], "both_unknown");
            assert_eq!(comparison(&original, &original, field)["difference"], "equal");
        }
        assert_eq!(project.openems_network(run).unwrap(), original);
        assert_eq!(project.desktop_saved_ports(current).unwrap(), saved);
        assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
    }
}
