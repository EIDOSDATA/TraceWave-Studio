//! @brief 공개 RC10 CAD 메시와 부속 파일을 대조한다.

use super::*;

/// @brief 원본 외부의 사본에서만 매니페스트 해시를 바꿔 손상 검출을 시험한다.
#[test]
#[ignore = "공개 RC10의 CAD 게시 결과와 봉인 파일이 필요합니다."]
fn published_rc10_mesh()
{
    let evidence = std::env::var_os("TRACEWAVE_RC10_CAD_EVIDENCE").unwrap();
    let evidence = Path::new(&evidence);
    let workspace = tempfile::tempdir().unwrap();
    let native = std::env::var_os("TRACEWAVE_RC10_CAD_OUTPUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| workspace.path().join("Rust CAD"));
    assert!(!native.exists(), "검수용 출력은 새 프로젝트 경로여야 합니다.");
    let manifest_path = evidence.join("manifest.json");
    let initial = read_json(&evidence.join("initial.json"));
    let project = Project::create(&native, &initial).unwrap();
    let mut manifest = read_json(&manifest_path);
    for file in manifest["artifacts"].as_array().unwrap()
    {
        if !matches!(file["role"].as_str(), Some("display_mesh" | "sidecar"))
        {
            continue;
        }
        stage_artifact(&evidence.join("RC10 CAD"), &native, file);
    }
    let mesh = project.read_cad_mesh(&manifest_path).unwrap();
    assert_eq!(mesh.revision_id, project.head());
    let bodies = mesh.bodies.len();
    let triangles: usize = mesh.bodies.iter().map(|body| body.triangles.len()).sum();
    assert!(bodies > 1 && triangles > 10);
    assert_eq!(serde_json::json!(mesh.run_id), manifest["run_id"]);
    let input = &mut manifest["artifacts"].as_array_mut().unwrap().iter_mut()
        .find(|entry| entry["role"] == "display_mesh").unwrap()["sha256"];
    *input = serde_json::json!("00");
    let tampered = workspace.path().join("tampered-manifest.json");
    fs::write(&tampered, canonical_bytes(&manifest).unwrap()).unwrap();
    assert!(matches!(project.read_cad_mesh(&tampered), Err(Error::Integrity(_))));
    println!("CAD 실행 {}, 개정 {}, 몸체 {bodies}, 삼각형 {triangles}", mesh.run_id, mesh.revision_id);
}
