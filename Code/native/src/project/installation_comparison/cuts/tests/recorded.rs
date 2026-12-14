//! @brief 승인 사본의 두 주파수와 세 관측량을 원래 방사 페이지 및 전력 지표와 대조한다.

use super::*;
use crate::project::recorded_fixture::open_copy;
use std::fs;

/// @brief 두 실행에서 각각 φ 0도와 90도의 직접 표본과 전체 최댓값을 확인한다.
#[test]
#[ignore = "TRACEWAVE_D23_REPORT에 격자 방사 연구 승인 사본이 필요합니다."]
fn approved_installation_patterns_match_pinned_samples() -> Result<()>
{
    let root = tempfile::tempdir().unwrap();
    let project = open_copy("TRACEWAVE_D23_REPORT", root.path(), "격자 방사 연구",
        "d24124950df0a36c4a8c6e0ca1e9b0f03d5eff0b63624f1bb6779793da5c8540");
    let file = project.root.join("state.json");
    let state = fs::read(&file).unwrap();
    let ids = ["393874f0-eda9-43a6-a51b-5002e63d7fdb", "dc73a065-7fa8-40d9-9b8a-8144bc7da59b"];
    let originals = ids.map(|id| project.describe_result(&json!({"kind":"solver","artifact_id":id})).unwrap());
    let mut report = project.compare_installation(&originals)?;
    assert_eq!(report.common, [[0,0], [1,1]]);
    for (index, frequency) in [2.5e9, 2.8e9].into_iter().enumerate()
    {
        for (name, quantity) in [("directivity", RadiationObservable::Directivity),
            ("gain", RadiationObservable::Gain), ("realized_gain", RadiationObservable::RealizedGain)]
        {
            let patterns = project.installation_patterns(&report, index, quantity)?;
            for (side, pattern) in patterns.iter().enumerate()
            {
                let detail = &originals[side];
                let metrics = project.read_pinned_metrics(&detail["source"], &detail["pin"])?;
                let row = &metrics["rows"][index];
                assert_eq!(row["frequency_hz"].as_f64(), Some(frequency));
                assert_eq!(pattern.peak_dbi, row[format!("{name}_dbi")].as_f64());
                let cuts = compare_pages(&project, detail, pattern, index, name)?;
                let peak = pattern.peak_dbi.unwrap();
                for (phi, samples) in [0, 90].into_iter().zip(cuts)
                {
                    assert_eq!(samples.len(), 7);
                    println!("CUT45|{index}|{name}|{side}|{phi}|{peak:.8}|{}", samples.join("|"));
                }
            }
        }
    }
    assert!(project.installation_patterns(&report, 0, RadiationObservable::Total).is_err());
    for (path, value) in [("/center_m/0",json!(222.)), ("/radius_m",json!(123.)),
        ("/theta_deg/1",json!(30.01)), ("/phi_deg/3",json!(89.99)),
        ("/rows/0/frequency_hz",json!(2500000001.)), ("/source_refs/0",Value::Null)]
    {
        let original = report.observations.clone();
        for observation in &mut report.observations
        {
            *observation.pointer_mut(path).unwrap() = value.clone();
        }
        assert!(matches!(project.installation_patterns(&report, 0, RadiationObservable::Gain),
            Err(Error::Integrity(_))));
        report.observations = original;
    }
    for (side, name) in [(0, "pcb_nf2ff.h5"), (1, "port_ut_1"), (1, "port_it_1")]
    {
        let path = project.root.join("runs").join(ids[side]).join("excitation-1").join(name);
        let mut bytes = fs::read(&path).unwrap();
        bytes[0] ^= 1;
        fs::write(&path, &bytes).unwrap();
        assert!(project.installation_patterns(&report, 1, RadiationObservable::Gain).is_err());
        bytes[0] ^= 1;
        fs::write(&path, bytes).unwrap();
        project.installation_patterns(&report, 1, RadiationObservable::Gain)?;
    }
    report.observations[1]["pin"] = originals[0]["pin"].clone();
    report.inputs[1]["pin"] = originals[0]["pin"].clone();
    assert!(project.installation_patterns(&report, 1, RadiationObservable::Gain).is_err());
    assert_eq!(fs::read(file).unwrap(), state);
    Ok(())
}

/// @brief 원문 정규화 전력과 선형 지표에서 다시 계산한 수치를 표시 하한 적용 전의 dBi와 비교한다.
fn compare_pages(project: &Project, detail: &Value, pattern: &RadiationPattern, index: usize,
    name: &str) -> Result<[Vec<String>; 2]>
{
    let mut cuts = [Vec::new(), Vec::new()];
    assert_eq!(pattern.theta_deg.len(), 7);
    assert_eq!(pattern.phi_deg.len(), 12);
    let mut offset = 0;
    while offset < 7
    {
        let page = project.read_pinned_radiation(&detail["source"], &detail["pin"],
            &json!({"frequency_index":index, "theta_offset":offset, "theta_limit":5,
                "observable":name, "display_scale":"db_amplitude"}))?;
        let linear = page["metrics"][format!("{name}_linear")].as_f64().unwrap();
        let count = page["theta_deg"].as_array().unwrap().len();
        assert!(count > 0);
        for local in 0..count
        {
            let theta = offset + local;
            assert_eq!(page["theta_deg"][local].as_f64(), Some(pattern.theta_deg[theta]));
            for (cut, angle) in cuts.iter_mut().zip([0., 90.])
            {
                let phi = pattern.phi_deg.iter().position(|value| *value == angle).unwrap();
                assert_eq!(page["phi_deg"][phi].as_f64(), Some(angle));
                let power = page["normalized_power"][local][phi].as_f64().unwrap() * linear;
                let expected = (power > 0.).then(|| 10. * power.log10());
                let db = pattern.sample(theta, phi).unwrap().decibels;
                assert_eq!(db, expected);
                assert_eq!(db, page["projection"][local][phi]["quantity_db"].as_f64());
                cut.push(db.map_or_else(|| "-inf".to_owned(), |value| format!("{value:.8}")));
            }
        }
        offset += count;
    }
    Ok(cuts)
}
