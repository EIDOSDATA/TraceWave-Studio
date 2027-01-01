//! @brief 실행 전 검사 상태와 카드 배치에 따른 검증 안내의 키보드 진입을 확인한다.

use super::{MeshPreview, ReviewPage, checked_report};
use serde_json::{Value, json};
use uuid::Uuid;

fn preview(report: Value) -> MeshPreview
{
    MeshPreview::Ready {
        request: Uuid::new_v4(), condition: Uuid::new_v4(), report,
        axis: 0, interval: None, gap: None, rule: None,
    }
}

/// @brief 계측 자료가 없어도 정상 입력 보고서는 남고 세로 배치의 입력 탭에만 안내 정지점이 생긴다.
#[test]
fn stacked_input_exposes_physical_scope_without_measurements()
{
    let ready = preview(json!({"model": {}, "desktop_scope": {"model_report": {"port_ids": ["P1"]}}}));
    let checked = checked_report(Some(&ready));
    assert_eq!(checked.unwrap()["desktop_scope"]["model_report"]["port_ids"][0], "P1");
    assert!(ReviewPage::Input.focus_physical(true, checked));
    assert!(!ReviewPage::Input.focus_physical(false, checked));
    assert!(!ReviewPage::Mesh.focus_physical(true, checked));
    assert!(!ReviewPage::Mesh.focus_physical(false, checked));
}

/// @brief 차단 사유와 검사 중 안내가 표시될 때는 이전 검사의 검증 안내에 다시 진입하지 않는다.
#[test]
fn pending_and_blocked_inputs_have_no_physical_focus()
{
    assert!(!ReviewPage::Input.focus_physical(true, checked_report(None)));
    for state in [
        MeshPreview::Running(Uuid::new_v4()),
        MeshPreview::Failed("검사 실패".to_owned()),
        preview(json!({"blocking_diagnostics": [{"code": "E_UNSUPPORTED"}]})),
        preview(json!({"model": {}, "desktop_scope": null})),
        preview(json!({"model": null, "desktop_scope": {}})),
    ]
    {
        let checked = checked_report(Some(&state));
        assert!(checked.is_none());
        assert!(!ReviewPage::Input.focus_physical(true, checked));
    }
}
