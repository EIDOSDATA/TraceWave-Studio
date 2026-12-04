//! @brief 실제 openEMS 두 포트 여기·취소·재시도에서 게시 경계를 확인한다.

use serde_json::Value;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tracewave_core::{Error, MoveRequest, Project};
use uuid::Uuid;

#[test]
#[ignore = "공식 openEMS 0.37.0 Windows 실행 파일이 필요합니다."]
fn native_openems_two_port()
{
    let binary = std::env::var_os("TRACEWAVE_OPENEMS").unwrap();
    let binary = Path::new(&binary);
    let temporary = tempfile::tempdir().unwrap();
    let folder = temporary.path().join("복소 산출물 시험");
    let initial = serde_json::from_slice(include_bytes!("fixtures/initial.json")).unwrap();
    let mut project = Project::create(&folder, &initial).unwrap();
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
    let original_revision = project.saved_revision();
    let receipt = project.move_conductor(&MoveRequest {
        request_key: Uuid::new_v4(), command_id: Uuid::new_v4(), geometry_id: Uuid::from_u128(3),
        expected_revision: original_revision, dx_mm: 1.0, dy_mm: 0.0,
    }).unwrap();
    project.save(receipt.new_revision).unwrap();
    drop(project);
    let project = Project::open(&folder).unwrap();
    assert_ne!(project.saved_revision(), original_revision);
    let results = project.openems_datasets().unwrap();
    let first_id = serde_json::from_value(manifest["provenance"]["run_id"].clone()).unwrap();
    let retry_id = serde_json::from_value(new_network["provenance"]["run_id"].clone()).unwrap();
    assert_eq!(results.iter().map(|item| item.id).collect::<Vec<_>>(), [retry_id, first_id]);
    assert!(results.iter().all(|item| item.created_revision == original_revision));
    assert_eq!(project.openems_network(first_id).unwrap(), network);
    let trace = project.openems_reflection(first_id).unwrap();
    assert_eq!(trace.samples.len(), 31);
    assert_eq!(trace.samples[0].frequency_hz, 1e9);
    assert_eq!(trace.samples[0].value, Some(serde_json::from_value(network["values_ri"][0][0][0].clone()).unwrap()));
    assert_eq!(trace.reference_plane.as_deref(), network["reference_planes"][0].as_str());
    fs::write(published.with_file_name("network.json"), b"{}").unwrap();
    assert!(matches!(project.openems_network(first_id), Err(Error::Integrity(_))));
    assert_eq!(project.openems_network(retry_id).unwrap(), new_network);
    assert_eq!(fs::read_dir(folder.join("runs")).unwrap().count(), 2);
    println!("네이티브 두 여기 {:?}, 1 GHz 행렬 {}, 조건수 {}",
        manifest["runs"], network["values_ri"][0], network["conditions"]["max_incident_matrix_condition"]);
}
