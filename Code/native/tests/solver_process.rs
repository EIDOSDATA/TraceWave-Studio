//! @brief 실제 openEMS 두 포트 여기·취소·재시도에서 게시 경계를 확인한다.

use serde_json::Value;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tracewave_core::{Error, Project};

#[test]
#[ignore = "공식 openEMS 0.37.0 Windows 실행 파일이 필요합니다."]
fn native_openems_two_port()
{
    let binary = std::env::var_os("TRACEWAVE_OPENEMS").unwrap();
    let binary = Path::new(&binary);
    let temporary = tempfile::tempdir().unwrap();
    let folder = temporary.path().join("복소 산출물 시험");
    let initial = serde_json::from_slice(include_bytes!("fixtures/initial.json")).unwrap();
    let project = Project::create(&folder, &initial).unwrap();
    let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/two_port.json");
    let cancelled = AtomicBool::new(false);
    let published = project.solve_openems(binary, &input, &cancelled).unwrap();
    let result = fs::read(&published).unwrap();
    let manifest: Value = serde_json::from_slice(&result).unwrap();
    let network: Value = serde_json::from_slice(&fs::read(published.with_file_name("network.json")).unwrap()).unwrap();
    assert_eq!(manifest["runs"][0]["statistics"]["state"], "end_criterion_reached");
    assert_eq!(manifest["runs"][1]["statistics"]["state"], "end_criterion_reached");
    assert_eq!(network["frequency_hz"].as_array().unwrap().len(), 31);
    assert_eq!(network["z0_ohm"][0], serde_json::json!([[50.0, 0.0], [75.0, 0.0]]));
    assert_eq!(network["values_ri"].as_array().unwrap().len(), 31);
    let mut count = 0;
    for sample in network["values_ri"].as_array().unwrap()
    {
        for row in sample.as_array().unwrap()
        {
            for value in row.as_array().unwrap()
            {
                assert!(value[0].as_f64().unwrap().is_finite() && value[1].as_f64().unwrap().is_finite());
                count += 1;
            }
        }
    }
    assert_eq!(count, 124);
    let touchstone = fs::read_to_string(published.with_file_name("network.s2p")).unwrap();
    let lines: Vec<_> = touchstone.lines().collect();
    assert_eq!(&lines[..8], &[
        "[Version] 2.0", "# Hz S RI R 50", "[Number of Ports] 2", "[Two-Port Data Order] 12_21",
        "[Number of Frequencies] 31", "[Reference] 50 75", "[Matrix Format] Full", "[Network Data]",
    ]);
    assert_eq!(lines.len(), 40);
    for (index, row) in lines[8..39].iter().enumerate()
    {
        let fields: Vec<f64> = row.split_ascii_whitespace().map(|field| field.parse().unwrap()).collect();
        let values = network["values_ri"][index].as_array().unwrap().iter()
            .flat_map(|row| row.as_array().unwrap()).flat_map(|value| value.as_array().unwrap())
            .map(|component| component.as_f64().unwrap());
        let expected: Vec<_> = std::iter::once(network["frequency_hz"][index].as_f64().unwrap()).chain(values).collect();
        assert_eq!(fields, expected);
    }
    assert_eq!(lines[39], "[End]");
    let sealed = fs::read(published.with_file_name("network.json")).unwrap();
    std::thread::scope(|scope| {
        let observed = scope.spawn(|| {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(20)
            {
                for entry in fs::read_dir(&folder).unwrap()
                {
                    let entry = entry.unwrap();
                    if entry.file_name().to_string_lossy().starts_with("openems-")
                    {
                        let log = entry.path().join("output/excitation-1/native.log");
                        if fs::read_to_string(log).is_ok_and(|text| text.contains("Running FDTD engine"))
                        {
                            cancelled.store(true, Ordering::Release);
                            return true;
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            cancelled.store(true, Ordering::Release);
            false
        });
        assert!(matches!(project.solve_openems(binary, &input, &cancelled), Err(Error::Cancelled(_))));
        assert!(observed.join().unwrap());
    });
    assert_eq!(fs::read_dir(folder.join("runs")).unwrap().count(), 1);
    assert_eq!(fs::read(&published).unwrap(), result);
    assert_eq!(fs::read(published.with_file_name("network.json")).unwrap(), sealed);
    cancelled.store(false, Ordering::Release);
    let retried = project.solve_openems(binary, &input, &cancelled).unwrap();
    assert_ne!(published, retried);
    assert_eq!(fs::read_dir(folder.join("runs")).unwrap().count(), 2);
    let new_network: Value = serde_json::from_slice(&fs::read(retried.with_file_name("network.json")).unwrap()).unwrap();
    assert_eq!(network["values_ri"], new_network["values_ri"]);
    println!("네이티브 두 여기 {:?}, 1 GHz 행렬 {}, 조건수 {}",
        manifest["runs"], network["values_ri"][0], network["conditions"]["max_incident_matrix_condition"]);
}
