//! @brief 평면과 체적의 두 실행에서 원본별 여섯 필드 성분과 실제 좌표를 대조한다.

use super::*;
use crate::project::recorded_fixture::copy_project;
use std::{fs, path::PathBuf};

/// @brief 승인 자료의 지문을 확인한 후 임시 사본에서만 필드 원문을 열고 오류를 재현한다.
#[test]
#[ignore = "TRACEWAVE_FIELD_PROJECTION_ROOT 아래 평면과 체적 승인 사본이 필요합니다."]
fn approved_installation_fields_match_both_recorded_monitors() -> Result<()>
{
    let base = PathBuf::from(std::env::var_os("TRACEWAVE_FIELD_PROJECTION_ROOT").unwrap());
    for (folder, hash, runs) in [
        ("평면", "225c56256589a17c07bd7043c98c3843c8bd0aeb49a5d9525a0403f623ecfc69",
            ["870e9df4-a25d-4cca-a6c7-9a6600eafafe", "993eb5d2-1013-4f6a-a3ed-f55ce60d8512"]),
        ("체적", "d584c53f614d474a144df7f54eff41fe7c66f63e6fba29a454ad87e53d4c3057",
            ["88d8e5d1-be43-48e6-b325-2d66c9415a1f", "e2e4f710-0ab5-41aa-be9f-ba4ef0f92484"]),
    ]
    {
        let original = base.join(folder).join("Rust");
        let state = fs::read(original.join("state.json")).unwrap();
        assert_eq!(crate::canonical::sha256(&state), hash);
        let root = tempfile::tempdir().unwrap();
        let copy = root.path().join("Rust");
        copy_project(&original, &copy);
        let project = Project::open(&copy)?;
        let details = runs.map(|id| project.describe_result(&json!({"kind":"solver","artifact_id":id})).unwrap());
        let mut report = project.compare_installation(&details)?;
        assert!(report.common.is_empty());
        let descriptions = project.installation_fields(&report)?;
        for (side, description) in descriptions.iter().enumerate()
        {
            assert_eq!(description["source"], details[side]["source"]);
            assert_eq!(description["pin"], details[side]["pin"]);
            let monitors = description["monitors"].as_array().unwrap();
            assert_eq!(monitors.len(), 2);
            for monitor in monitors
            {
                let components = monitor["components"].as_array().unwrap();
                assert_eq!(components.len(), 3);
                for component in components
                {
                    compare_center(&project, &report, side, monitor, component)?;
                }
            }
            let path = copy.join("runs").join(runs[side]).join("excitation-1");
            for file in ["pcb_probe_E.h5", "pcb_probe_H.h5"]
            {
                let target = path.join(file);
                let mut bytes = fs::read(&target).unwrap();
                bytes[0] ^= 1;
                fs::write(&target, &bytes).unwrap();
                assert!(project.installation_fields(&report).is_err());
                assert!(project.installation_field_sample(&report, 1 - side, 2.5e9, "Ex").is_err());
                bytes[0] ^= 1;
                fs::write(&target, &bytes).unwrap();
                assert_eq!(project.installation_fields(&report)?, descriptions);
            }
        }
        assert!(project.installation_field_sample(&report, 0, 2500000001., "Hz").is_err());
        assert!(project.installation_field_sample(&report, 2, 2.5e9, "Ex").is_err());
        assert!(project.installation_field_sample(&report, 0, 2.5e9, "E").is_err());
        report.observations[0]["pin"] = Value::Null;
        assert!(project.installation_fields(&report).is_err());
        assert_eq!(fs::read(copy.join("state.json")).unwrap(), state);
        assert_eq!(fs::read(original.join("state.json")).unwrap(), state);
    }
    Ok(())
}

/// @brief 원래 격자 크기로 만든 인접 표본 포함 영역의 마지막 값과 한 점 조회를 대조한다.
fn compare_center(project: &Project, report: &InstallationComparison, side: usize,
    monitor: &Value, component: &Value) -> Result<()>
{
    let detail = &report.inputs[side];
    let id = detail["source"]["artifact_id"].as_str().unwrap();
    let label = component["label"].as_str().unwrap();
    let [x, y, z] = [0, 1, 2].map(|axis| component["shape"][axis].as_u64().unwrap() as usize / 2);
    let [u, v] = [x.min(1), y.min(1)];
    let query = json!({
        "monitor_id":monitor["monitor_id"], "component":component["component"], "frequency_index":0,
        "plane":{"normal_axis":"z", "index":z}, "stride":1,
        "roi":{"u_start":x-u, "v_start":y-v, "u_count":u+1, "v_count":v+1}
    });
    let page = project.read_pinned_fields(&detail["source"], &detail["pin"], FieldQuery::Page(&query))?;
    let actual = project.installation_field_sample(report, side, 2.5e9, label)?;
    assert_eq!(actual["source_ref"], monitor["source_ref"]);
    assert_eq!(actual["frequency_hz"].as_f64(), Some(2.5e9));
    assert_eq!(actual["values_ri"][0][0], page["values_ri"][v][u]);
    assert_eq!(actual["u_coordinates_mm"][0], page["u_coordinates_mm"][u]);
    assert_eq!(actual["v_coordinates_mm"][0], page["v_coordinates_mm"][v]);
    assert_eq!(actual["normal_position_mm"], page["normal_position_mm"]);
    let px = page["u_coordinates_mm"][u].as_f64().unwrap();
    let py = page["v_coordinates_mm"][v].as_f64().unwrap();
    let pz = page["normal_position_mm"].as_f64().unwrap();
    let re = page["values_ri"][v][u][0].as_f64().unwrap();
    let im = page["values_ri"][v][u][1].as_f64().unwrap();
    let hash = page["source_ref"]["sha256"].as_str().unwrap();
    println!("FIELD45|{id}|{label}|{px:.8}|{py:.8}|{pz:.8}|{re:.8e}|{im:.8e}|{hash}");
    Ok(())
}
