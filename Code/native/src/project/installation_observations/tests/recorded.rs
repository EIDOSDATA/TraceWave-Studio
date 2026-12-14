//! @brief 설치 비교의 두 주파수를 실제 방사 연구 사본의 직접 마커와 전력 표에 대조한다.

use crate::project::recorded_fixture::open_copy;
use crate::{Error, PinnedResultQuery, Result};
use serde_json::json;
use std::fs;

/// @brief 같은 입력 개정의 두 실행에서 2.5 GHz의 S11 누락과 2.8 GHz의 서로 다른 반사를 확인한다.
#[test]
#[ignore = "TRACEWAVE_D23_REPORT에 격자 방사 연구 승인 사본이 필요합니다."]
fn approved_radiation_rows_keep_their_own_exact_reflections() -> Result<()>
{
    let root = tempfile::tempdir().unwrap();
    let project = open_copy("TRACEWAVE_D23_REPORT", root.path(), "격자 방사 연구",
        "d24124950df0a36c4a8c6e0ca1e9b0f03d5eff0b63624f1bb6779793da5c8540");
    let file = project.root.join("state.json");
    let state = fs::read(&file).unwrap();
    let mut previous = None;
    for (id, expected) in [
        ("393874f0-eda9-43a6-a51b-5002e63d7fdb", 166.25009115),
        ("dc73a065-7fa8-40d9-9b8a-8144bc7da59b", 168.59927374),
    ]
    {
        let source = json!({"kind":"solver", "artifact_id":id});
        let pin = project.describe_result(&source)?["pin"].clone();
        let view = project.installation_observations(&source, &pin)?;
        assert_eq!(view["pin"], pin);
        assert_eq!(view["frequency_hz"], json!([2.5e9, 2.8e9]));
        assert_eq!(view["theta_deg"].as_array().unwrap().len(), 7);
        assert_eq!(view["phi_deg"].as_array().unwrap().len(), 12);
        assert!(view["rows"][0]["s11"].is_null());
        assert!(view["rows"][0]["s11_reason"].is_string());
        let marker = project.read_pinned_result(&source, &pin,
            PinnedResultQuery::Marker { channel: [0, 0], frequency_hz: 2.8e9 })?;
        let point = &view["rows"][1]["s11"];
        assert_eq!(point, &marker["point"]);
        assert!((point["vswr"].as_f64().unwrap() - expected).abs() < 5.1e-9);
        let power = project.read_pinned_metrics(&source, &pin)?;
        for index in 0..2
        {
            for key in ["incident", "reflected", "accepted", "radiated", "radiation_efficiency", "total_efficiency"]
            {
                assert_eq!(view["rows"][index][key], power["rows"][index][key]);
            }
        }
        if let Some(other) = previous.replace(pin)
        {
            assert!(matches!(project.installation_observations(&source, &other), Err(Error::Integrity(_))));
        }
    }
    assert_eq!(fs::read(file).unwrap(), state);
    Ok(())
}
