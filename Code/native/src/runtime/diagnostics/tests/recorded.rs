//! @brief 436의 적용 실패와 후보 성공 기록을 작업자 재실행 없이 원래 경로와 함께 내보낸다.

use super::*;
use crate::canonical::sha256;
use std::path::PathBuf;

/// @brief 봉인한 보고서에서 성공과 실패를 구분하고 원래 응답 문구를 유지한다.
fn outcome(worker: &Value) -> Result<String, String>
{
    let detail = worker["detail"].as_str().unwrap().to_owned();
    match worker["status"].as_str().unwrap()
    {
        "confirmed" => Ok(detail),
        "needs_attention" => Err(detail),
        status => panic!("기록하지 않은 작업자 상태 {status}"),
    }
}

/// @brief 적용 경로와 후보 경로의 두 JSON을 대조하고 다른 기록을 같은 경로에 저장할 수 없는지 확인한다.
#[test]
#[ignore = "436 환경 진단의 실패 및 후보 JSON 사본이 필요합니다."]
fn recorded_active_and_candidate_reports_keep_original_worker_details()
{
    let source = PathBuf::from(std::env::var_os("TRACEWAVE_UI23_DIAGNOSTICS").unwrap());
    let output = tempfile::tempdir().unwrap();
    let first = output.path().join("실패 진단.json");
    for (name, scope, digest) in [
        ("실패 진단.json", "active", "740797267116e12b36d018112af6d879455b9f36dd0daf15690b011065b1e69d"),
        ("후보 진단.json", "candidate", "8fbdbbfefa74c17d72e609eb80fedf020229fd1c7f37acd80a62a089f28717e7"),
    ]
    {
        let raw = fs::read(source.join(name)).unwrap();
        assert_eq!(sha256(&raw), digest);
        let mut expected: Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(expected["scope"], scope);
        let paths = DesktopRuntimePaths
        {
            cad: serde_json::from_value(expected["cad"]["path"].clone()).unwrap(),
            openems: serde_json::from_value(expected["openems"]["path"].clone()).unwrap(),
        };
        let check = DesktopRuntimeCheck
        {
            checked_at: expected["checked_at"].as_str().unwrap().to_owned(),
            cad: outcome(&expected["cad"]),
            openems: outcome(&expected["openems"]),
        };
        assert!(check.cad.is_ok());
        assert_eq!(check.openems.is_ok(), scope == "candidate");
        let target = output.path().join(name);
        let gui = expected["gpui_version"].as_str().unwrap();
        check.save_report(&target, &paths, scope, gui).unwrap();
        let generated = fs::read(&target).unwrap();
        if scope == "candidate"
        {
            let previous = fs::read(&first).unwrap();
            assert!(matches!(check.save_report(&first, &paths, scope, gui),
                Err(Error::Io(error)) if error.kind() == ErrorKind::AlreadyExists));
            assert_eq!(fs::read(&first).unwrap(), previous);
        }
        if expected["platform"] == env::consts::OS && expected["architecture"] == env::consts::ARCH
            && expected["core_version"] == DesktopRuntimeCheck::core_version()
        {
            assert_eq!(sha256(&generated), digest);
        }
        expected["platform"] = Value::from(env::consts::OS);
        expected["architecture"] = Value::from(env::consts::ARCH);
        expected["core_version"] = Value::from(DesktopRuntimeCheck::core_version());
        assert_eq!(serde_json::from_slice::<Value>(&generated).unwrap(), expected);
    }
    assert!(!output.path().join(PATHS_FILE).exists());
    assert_eq!(fs::read_dir(output.path()).unwrap().count(), 2);
}
