//! @brief STEP 표시 자료의 개정·봉인·실행 결합과 크기 및 손상 거부를 검사한다.

use super::{CAD_PROFILE, FILE_LIMIT, Selection, reference};
use crate::canonical::sha256;
use crate::{Project, Result, canonical_bytes, canonical_hash};
use serde_json::{Value, json};
use std::fs;
use uuid::Uuid;

/// @brief 비교에 필요한 실행과 원본 참조를 같은 사본에서 만든다.
fn record(revision: Uuid, snapshot: Uuid, run: Uuid, digest: &str) -> Value
{
    let input = json!({"revision_id":revision, "snapshot_id":snapshot});
    let references = ["display_mesh","sidecar","step"].map(|role|
        json!({"role":role, "run_id":run, "profile_id":CAD_PROFILE, "snapshot_id":snapshot, "sha256":digest, "bytes":1}));
    let projection = json!({"projection_purpose":"step", "run_id":run, "snapshot":input, "artifacts":references});
    json!({"operation_method":"export.build", "profile":CAD_PROFILE, "snapshot":input,
        "manifest_sha256":digest, "manifest":projection, "result":projection})
}

/// @brief 작업만 같거나 개정만 같은 다른 자료로 이전 표시 상태를 재사용할 수 없다.
#[test]
fn rejects_mismatched_revision_snapshot_run_or_publication()
{
    let revision = Uuid::from_u128(1);
    let snapshot = Uuid::from_u128(2);
    let run = Uuid::from_u128(3);
    let digest = sha256(b"step");
    let selection = Selection { revision, snapshot, manifest: &digest };
    let saved = record(revision, snapshot, run, &digest);
    assert!(selection.verify(&saved, run).is_ok());
    for path in ["/snapshot/revision_id", "/snapshot/snapshot_id", "/manifest/run_id",
        "/manifest/projection_purpose", "/result/projection_purpose", "/operation_method",
        "/manifest/snapshot/snapshot_id", "/result/snapshot/revision_id", "/manifest/artifacts/1/sha256",
        "/result/artifacts/0/run_id", "/manifest_sha256"]
    {
        let mut invalid = saved.clone();
        *invalid.pointer_mut(path).unwrap() = json!(Uuid::from_u128(8));
        assert!(selection.verify(&invalid, run).is_err(), "{path}");
    }
    let previous = record(Uuid::from_u128(4), snapshot, run, &digest);
    assert!(selection.verify(&previous, run).is_err());
}

/// @brief 기록이 없거나 중복되거나 상한을 넘은 자료를 열기 전에 거절한다.
#[test]
fn requires_unique_bounded_references_with_canonical_digests()
{
    let mut file = json!({"role":"display_mesh", "sha256":sha256(b"mesh"), "bytes":FILE_LIMIT});
    assert!(reference(&json!({"artifacts":[file]}), "display_mesh").is_ok());
    assert!(reference(&json!({"artifacts":[]}), "display_mesh").is_err());
    assert!(reference(&json!({"artifacts":[file,file]}), "display_mesh").is_err());
    for length in [0, FILE_LIMIT + 1, u64::MAX]
    {
        file["bytes"] = json!(length);
        assert!(reference(&json!({"artifacts":[file]}), "display_mesh").is_err());
    }
    file["bytes"] = json!(10);
    file["sha256"] = json!("wrong");
    assert!(reference(&json!({"artifacts":[file]}), "display_mesh").is_err());
}

/// @brief 임시 프로젝트의 봉인된 표시 메시를 읽고 파일 변조와 잘못된 삼각형을 거절한다.
#[test]
fn changed_mesh_bytes_length_and_bad_indices_cannot_be_displayed() -> Result<()>
{
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("정투영 시험");
    let document = json!({"schema_version":"rfad.project/0.6", "project_id":Uuid::new_v4(), "revision_id":Uuid::new_v4(),
        "parent_revision_ids":[], "metadata":{"name":"보존 메시"}});
    let project = Project::create(&root, &document)?;
    let run = Uuid::new_v4();
    let snapshot = json!({"project_id":project.id(), "revision_id":project.head(), "snapshot_id":Uuid::new_v4(),
        "content_hash":canonical_hash(&document)?});
    let mapping = json!({"id":Uuid::new_v4(), "layer_id":Uuid::new_v4(), "source_entity_ids":[Uuid::new_v4()],
        "role":"dielectric"});
    let mut body = mapping.clone();
    body["vertices"] = json!([[0,0,0],[1,0,0],[0,1,0]]);
    body["triangles"] = json!([[0,1,2]]);
    let mut mesh = json!({"schema":"rfad.display-mesh/0.1","snapshot":snapshot,"run_id":run,
        "unit":"mm","purpose":"display_only","linear_deflection_mm":0.05,"angular_deflection_rad":0.15,"bodies":[body]});
    let projection = sha256(b"projection");
    let sidecar = json!({"schema":"rfad.step-sidecar/0.1","snapshot":snapshot,"run_id":run,"profile":CAD_PROFILE,
        "projection_sha256":projection,"source_semantics":document,"body_map":[mapping]});
    fs::create_dir_all(root.join("projects/test"))?;
    let artifact = |role: &str, value: &Value| -> Result<Value>
    {
        let uri = format!("projects/test/{role}.json");
        let bytes = canonical_bytes(value)?;
        fs::write(root.join(&uri), &bytes)?;
        Ok(json!({"uri":uri,"role":role,"sha256":sha256(&bytes),"bytes":bytes.len(),"run_id":run,
            "snapshot_id":snapshot["snapshot_id"],"profile_id":CAD_PROFILE,"status":"generated_unverified"}))
    };
    let mesh_file = artifact("display_mesh", &mesh)?;
    let sidecar_file = artifact("sidecar", &sidecar)?;
    let mut manifest = json!({"schema":"rfad.cad-manifest/0.1","status":"generated_unverified","projection_purpose":"step",
        "snapshot":snapshot,"run_id":run,"input_sha256":projection,"artifacts":[mesh_file,sidecar_file]});
    assert_eq!(project.decode_cad_mesh(&manifest)?.bodies.len(), 1);
    let path = root.join("projects/test/display_mesh.json");
    let mut altered = fs::read(&path)?;
    altered[0] ^= 1;
    fs::write(&path, &altered)?;
    assert!(project.decode_cad_mesh(&manifest).is_err());
    altered.push(0);
    fs::write(&path, &altered)?;
    assert!(project.decode_cad_mesh(&manifest).is_err());
    mesh["bodies"][0]["triangles"] = json!([[0,1,9]]);
    manifest["artifacts"][0] = artifact("display_mesh", &mesh)?;
    assert!(project.decode_cad_mesh(&manifest).is_err());
    Ok(())
}
