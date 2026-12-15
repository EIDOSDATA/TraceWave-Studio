//! @brief 실행 전 독립 손실 명령의 개정·조건·검사 범위와 차단 사유를 검증한다.

use super::*;
use serde_json::json;

/// @brief 실제 차단 응답처럼 모델이 없고 코드와 필드 경로가 짝을 이루는 검사를 만든다.
fn blocked(revision: Uuid, condition: Uuid, request: Uuid, path: &str) -> MeshPreview
{
    let report = json!({
        "revision_id": revision,
        "blocking_total": 1,
        "blocking_diagnostics": [{"code": "E_UNSUPPORTED", "details": {"field_path": path}}]
    });
    MeshPreview::Ready { request, condition, report, axis: 0, interval: None, gap: None, rule: None }
}

/// @brief 같은 조건과 새 검사, 다른 조건과 이전 개정에 같은 이동 명령을 허용하지 않는다.
#[test]
fn jump_is_bound_to_one_saved_selection_and_preview()
{
    let revision = Uuid::new_v4();
    let condition = Uuid::new_v4();
    let request = Uuid::new_v4();
    let original = json!({"id": condition, "settings": {"power_balance": {"max_relative_residual": 0.03}}});
    let preview = blocked(revision, condition, request, "settings.power_balance");
    let link = loss_link(revision, &original, &preview).unwrap();
    assert_eq!(link, LossLink { revision, condition, request });
    let later = blocked(revision, condition, Uuid::new_v4(), "settings.power_balance");
    assert_ne!(Some(link), loss_link(revision, &original, &later));
    assert!(loss_link(Uuid::new_v4(), &original, &preview).is_none());
    let mut changed = original.clone();
    changed["id"] = json!(Uuid::new_v4());
    assert!(loss_link(revision, &changed, &preview).is_none());
    let mut radiation = original;
    radiation["settings"]["power_balance"] = Value::Null;
    assert!(loss_link(revision, &radiation, &preview).is_none());
}

/// @brief 다른 미지원 항목이나 다른 오류 코드, 아직 끝나지 않은 검사에는 손실 명령을 표시하지 않는다.
#[test]
fn only_matching_blocking_diagnostics_allow_navigation()
{
    let revision = Uuid::new_v4();
    let condition = Uuid::new_v4();
    let request = Uuid::new_v4();
    let selected = json!({"id": condition, "settings": {"power_balance": {"max_relative_residual": 0.03}}});
    let matches = |preview: &MeshPreview| loss_link(revision, &selected, preview).is_some();
    assert!(!matches(&MeshPreview::Running(request)));
    assert!(!matches(&MeshPreview::Failed("검사 실패".to_owned())));
    let mut preview = blocked(revision, condition, request, "settings.local_mesh");
    assert!(!matches(&preview));
    if let MeshPreview::Ready { report, .. } = &mut preview
    {
        report["blocking_diagnostics"][0]["details"]["field_path"] = json!("settings.power_balance");
        report["blocking_diagnostics"][0]["code"] = json!("E_SCHEMA");
    }
    assert!(!matches(&preview));
    if let MeshPreview::Ready { report, .. } = &mut preview
    {
        report["blocking_diagnostics"].as_array_mut().unwrap().push(json!({
            "code": "E_UNSUPPORTED", "details": {"field_path": "settings.power_balance"}
        }));
        report["blocking_total"] = json!(2);
    }
    assert!(matches(&preview));
    if let MeshPreview::Ready { report, .. } = &mut preview
    {
        report["model"] = json!({});
    }
    assert!(!matches(&preview));
}
