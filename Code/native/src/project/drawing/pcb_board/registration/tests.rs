//! @brief PCB 매니페스트와 작업 결과 사이의 누락, 중복 및 역할 오등록을 검증한다.

mod recorded;

use super::check;
use crate::Error;
use serde_json::{Value, json};
use uuid::Uuid;

const FOLDER: &str = "projects/시험/artifacts/실행";
const PRODUCER: &str = "tracewave.cam/0.1";

/// @brief 같은 실행에서 나온 두 파일을 등록 순서와 무관하게 대조할 수 있게 구성한다.
fn publication() -> (Value, Value, Uuid)
{
    let run = Uuid::new_v4();
    let snapshot = Uuid::new_v4();
    let profile = "rfad.exchange.cam/0.1";
    let artifact = |name: &str, role: &str, media: &str|
    {
        json!({"uri":format!("{FOLDER}/{name}"), "artifact_id":Uuid::new_v5(&run, name.as_bytes()),
            "run_id":run, "snapshot_id":snapshot, "profile_id":profile, "producer":PRODUCER,
            "role":role, "media_type":media, "status":"generated_unverified", "bytes":19, "sha256":"a".repeat(64)})
    };
    let payload = artifact("outline.gbr", "fabrication_geometry", "application/x-gerber");
    let index = artifact("manifest.json", "manifest", "application/json");
    let result = json!({"snapshot":{"snapshot_id":snapshot}, "format":"gerber_job", "profile":profile,
        "artifacts":[index, payload], "status":"generated_unverified", "kernel_independent":false,
        "manufacturing_verified":false, "physics_verified":false});
    let manifest = json!({"run_id":run, "source_snapshot":result["snapshot"], "profile":profile,
        "format":"gerber_job", "status":"generated_unverified",
        "files":[{"path":"outline.gbr", "role":"fabrication_geometry", "media_type":"application/x-gerber",
            "bytes":19, "sha256":"a".repeat(64)}]});
    (result, manifest, run)
}

/// @brief 파일의 내용 해시가 같아도 매니페스트나 본문의 소유 정보와 역할이 바뀌면 차단한다.
#[test]
fn registration_checks_payload_and_manifest_identity_before_reception()
{
    let (result, manifest, run) = publication();
    check(&result, &manifest, FOLDER, run, PRODUCER).unwrap();
    for index in 0..=1
    {
        for field in ["artifact_id", "uri", "run_id", "snapshot_id", "producer", "profile_id", "role", "media_type", "status"]
        {
            let mut changed = result.clone();
            changed["artifacts"][index][field] = json!("변경");
            assert!(matches!(check(&changed, &manifest, FOLDER, run, PRODUCER), Err(Error::Integrity(_))), "{field}");
        }
    }
    for field in ["sha256", "bytes"]
    {
        let mut changed = result.clone();
        changed["artifacts"][1][field] = Value::Null;
        assert!(check(&changed, &manifest, FOLDER, run, PRODUCER).is_err());
    }
}

/// @brief 매니페스트 밖의 파일이나 발행만으로 높인 검증 상태를 수신하지 않는다.
#[test]
fn extra_duplicate_missing_and_false_certification_are_rejected()
{
    let (result, manifest, run) = publication();
    for field in ["manufacturing_verified", "physics_verified", "kernel_independent"]
    {
        let mut changed = result.clone();
        changed[field] = json!(true);
        assert!(check(&changed, &manifest, FOLDER, run, PRODUCER).is_err());
    }
    let index = &result["artifacts"][0];
    let payload = &result["artifacts"][1];
    for artifacts in [json!([index]), json!([index, index]), json!([index, payload, {"uri":"extra.gbr"}])]
    {
        let mut changed = result.clone();
        changed["artifacts"] = artifacts;
        assert!(check(&changed, &manifest, FOLDER, run, PRODUCER).is_err());
    }
}
