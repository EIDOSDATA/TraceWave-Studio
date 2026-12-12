//! @brief 상태 문자열이 같아도 검수 원문이나 제조 합격 범위가 다르면 ZIP 준비를 거절한다.

use super::*;

mod recorded;

/// @brief 같은 형식 검수 결과를 원래 발행의 세 보존 위치에 연결한다.
fn item(report: &Value) -> Value
{
    json!({"profile":CAM_PROFILE, "report":report, "manifest":{"verification":report}, "result":{"verification":report}})
}

/// @brief 파일 수를 바꾼 기록이나 누락한 보고서를 원판과 구분한다.
#[test]
fn passed_profile_alone_cannot_replace_a_registered_report()
{
    let report = json!({"schema":"rfad.exchange-verification/0.1", "profile":CAM_PROFILE, "status":"passed_profile",
        "reader":{"files":7, "holes":4}, "kernel_independent":false, "manufacturing_verified":false,
        "physics_verified":false, "recipient_application_verified":false});
    verification::check(&item(&report)).unwrap();
    for path in ["/report", "/result/verification", "/manifest/verification"]
    {
        let mut candidate = item(&report);
        candidate.pointer_mut(path).unwrap()["reader"]["files"] = json!(6);
        assert!(matches!(verification::check(&candidate), Err(Error::Integrity(_))));
        *candidate.pointer_mut(path).unwrap() = Value::Null;
        assert!(matches!(verification::check(&candidate), Err(Error::Integrity(_))));
    }
    for field in ["kernel_independent", "manufacturing_verified", "physics_verified", "recipient_application_verified"]
    {
        let mut claimed = report.clone();
        claimed[field] = json!(true);
        assert!(matches!(verification::check(&item(&claimed)), Err(Error::Integrity(_))));
    }
    for (field, value) in [("schema", "unknown"), ("profile", "other"), ("status", "failed")]
    {
        let mut changed = report.clone();
        changed[field] = json!(value);
        assert!(matches!(verification::check(&item(&changed)), Err(Error::Integrity(_))));
    }
}
