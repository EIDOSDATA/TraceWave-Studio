//! @brief 공개 RC10이 기록한 도체 이동과 Rust 저장 개정 및 과거 자료를 대조한다.

use super::*;

/// @brief 1 mm 이동을 저장한 뒤 재열기·재전송해 같은 영수증과 한 번만 이동한 좌표를 확인한다.
#[test]
#[ignore = "공개 RC10에서 획득한 비교 증거 폴더가 필요합니다."]
fn public_rc10()
{
    let evidence = std::env::var_os("TRACEWAVE_RC10_EVIDENCE").unwrap();
    let evidence = Path::new(&evidence);
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().join("Rust 작업 영역").join("도체 이동");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let initial = read_json(&evidence.join("initial.json"));
    let rc10 = read_json(&evidence.join("request.json"));
    let reference = read_json(&evidence.join("result.json"));
    let mut project = Project::create(&path, &initial).unwrap();
    let first = project.head();
    let request = MoveRequest
    {
        request_key: serde_json::from_value(rc10["request_key"].clone()).unwrap(),
        command_id: serde_json::from_value(rc10["input"]["command_id"].clone()).unwrap(),
        expected_revision: serde_json::from_value(rc10["input"]["expected_revision"].clone()).unwrap(),
        geometry_id: serde_json::from_value(rc10["input"]["values"]["id"].clone()).unwrap(),
        dx_mm: rc10["input"]["values"]["dx_mm"].as_f64().unwrap(),
        dy_mm: rc10["input"]["values"]["dy_mm"].as_f64().unwrap(),
    };
    assert_eq!((request.dx_mm, request.dy_mm), (1.0, 0.0));
    let dataset = serde_json::from_value(initial["extensions"]["rfad.network-library"]["datasets"][0]["id"].clone()).unwrap();
    let mut artifacts = Vec::new();
    for (kind, entry) in reference["artifacts"].as_object().unwrap()
    {
        let file = stage_artifact(&evidence.join("artifacts"), &path, entry);
        artifacts.push((kind, project.read_network_artifact(first, dataset, kind).unwrap(), file));
    }
    assert_eq!(artifacts.len(), 3);
    let receipt = project.move_conductor(&request).unwrap();
    let saved = project.save(receipt.new_revision).unwrap().clone();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    let reopened = project.read_revision(project.saved_revision()).unwrap();
    assert_eq!(project.saved_revision(), receipt.new_revision);
    assert_eq!(project.head(), project.saved_revision());
    let datasets = project.network_datasets(saved.id).unwrap();
    assert_eq!(datasets[0].id, dataset);
    let curve = project.reflection(saved.id, dataset).unwrap();
    assert_eq!(curve.reference_plane.as_deref(), Some("시험 기준면"));
    assert_eq!(curve.sample_index(1.5e9), Some(0));
    assert_eq!(curve.sample_index(1.500000001e9), Some(1));
    assert_eq!(curve.samples[0].value, Some([0.125, -0.25]));
    assert_eq!(curve.samples[1].value, Some([-0.375, 0.5]));
    assert_eq!(canonical_hash(&reopened).unwrap(), receipt.revision_hash);
    let mut mapped = reopened.clone();
    let expected = read_json(&evidence.join("moved.json"));
    mapped["revision_id"] = expected["revision_id"].clone();
    mapped["metadata"]["modified_at"] = expected["metadata"]["modified_at"].clone();
    assert_eq!(canonical_bytes(&mapped).unwrap(), fs::read(evidence.join("moved.json")).unwrap());
    let rc10_receipt = read_json(&evidence.join("receipt.json"));
    assert_eq!(canonical_hash(&mapped).unwrap(), rc10_receipt["revision_hash"].as_str().unwrap());
    assert_eq!(serde_json::json!(receipt.changed_ids), rc10_receipt["changed_ids"]);
    assert_eq!(serde_json::json!(receipt.project_id), rc10_receipt["project_id"]);
    let once = coordinates(&reopened);
    assert_eq!(project.move_conductor(&request).unwrap(), receipt);
    assert_eq!(coordinates(&project.read_revision(project.head()).unwrap()), once);
    for (index, original) in coordinates(&initial).into_iter().enumerate()
    {
        let offset = if index % 2 == 0
        {
            0.001
        }
        else
        {
            0.0
        };
        assert!((once[index] - original - offset).abs() <= 1e-15);
    }
    assert_eq!(project.revision(project.saved_revision()).unwrap(), &saved);
    assert_eq!(fs::read_dir(path.join("revisions")).unwrap().count(), 2);
    assert_eq!(canonical_bytes(&project.read_revision(first).unwrap()).unwrap(), fs::read(evidence.join("initial.json")).unwrap());
    for (kind, bytes, file) in artifacts
    {
        assert_eq!(project.read_network_artifact(first, dataset, kind).unwrap(), bytes);
        assert_eq!(project.read_network_artifact(saved.id, dataset, kind).unwrap(), bytes);
        if kind == "dataset"
        {
            let content: Value = serde_json::from_slice(&bytes).unwrap();
            let samples = reference["page"]["samples"].as_array().unwrap();
            for (index, sample) in samples.iter().enumerate()
            {
                assert_eq!(content["frequency_hz"][index], sample["frequency_hz"]);
                assert_eq!(content["values_ri"][index][0][0], serde_json::json!([sample["real"], sample["imag"]]));
            }
        }
        assert_eq!(fs::read(file).unwrap(), bytes);
    }
    println!("최초 개정 {first}, 저장 개정 {}, SHA-256 {}, 좌표 {:?} m", saved.id, saved.sha256, coordinates(&reopened));
}
