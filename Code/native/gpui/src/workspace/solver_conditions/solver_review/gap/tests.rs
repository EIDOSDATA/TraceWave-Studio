//! @brief 같은 폭을 가진 두 급전의 실제 위치와 검사별 명령 범위를 검증한다.

use super::*;
use serde_json::json;

/// @brief 최소 셀 세 개 뒤에 같은 폭의 두 급전이 있는 독립 검사 결과를 만든다.
fn preview(revision: Uuid, condition: Uuid) -> MeshPreview
{
    let report = json!({
        "revision_id": revision,
        "model": {},
        "desktop_scope": {},
        "mesh": {"interval_report": {"intervals": [
            {"kind":"minimum_cell", "axis":"x"},
            {"kind":"minimum_cell", "axis":"y"},
            {"kind":"minimum_cell", "axis":"z"},
            {"kind":"feed_gap", "axis":"z", "width_mm":1.0},
            {"kind":"feed_gap", "axis":"z", "width_mm":1.0}
        ]}}
    });
    MeshPreview::Ready { request: Uuid::new_v4(), condition, report, axis: 0, interval: None, gap: None, rule: None }
}

/// @brief 표시용 번호를 계산 구간의 위치로 사용하거나 목록 밖을 가리키지 않는다.
#[test]
fn minimum_cell_is_not_a_feed_gap()
{
    let mut result = preview(Uuid::new_v4(), Uuid::new_v4());
    assert!(!result.has_feed_gap(1));
    assert!(result.has_feed_gap(3));
    assert!(result.has_feed_gap(4));
    assert!(!result.has_feed_gap(5));
    if let MeshPreview::Ready { report, .. } = &mut result
    {
        report["mesh"]["interval_report"]["intervals"][4]["axis"] = json!("unknown");
    }
    assert!(!result.has_feed_gap(4));
}

/// @brief 선택 조건, 개정, 재검사 또는 차단 상태가 달라지면 이전 명령은 현재 결과에 적용되지 않는다.
#[test]
fn feed_gap_command_tracks_its_check()
{
    let revision = Uuid::new_v4();
    let condition = Uuid::new_v4();
    let mut result = preview(revision, condition);
    let original = Source::read(revision, condition, &result).unwrap();
    assert_ne!(Some(original), Source::read(revision, condition, &preview(revision, condition)));
    assert!(Source::read(revision, Uuid::new_v4(), &result).is_none());
    assert!(Source::read(Uuid::new_v4(), condition, &result).is_none());
    assert!(Source::read(revision, condition, &MeshPreview::Running(Uuid::new_v4())).is_none());
    if let MeshPreview::Ready { report, .. } = &mut result
    {
        report["blocking_diagnostics"] = json!([{"code":"E_UNSUPPORTED"}]);
    }
    assert!(Source::read(revision, condition, &result).is_none());
}

/// @brief 차단 원인 조회는 허용하지만 재검사 직전의 상세 명령은 승인하지 않는다.
#[test]
fn grid_detail_tracks_current_check_even_when_blocked()
{
    let revision = Uuid::new_v4();
    let condition = Uuid::new_v4();
    let mut result = preview(revision, condition);
    let old = Source::detail(revision, condition, &result).unwrap();
    assert_ne!(Some(old), Source::detail(revision, condition, &preview(revision, condition)));
    assert!(Source::detail(revision, Uuid::new_v4(), &result).is_none());
    assert!(Source::detail(Uuid::new_v4(), condition, &result).is_none());
    if let MeshPreview::Ready { report, .. } = &mut result
    {
        report["blocking_diagnostics"] = json!([{"code":"E_UNSUPPORTED"}]);
        report["mesh"] = json!(null);
    }
    assert_eq!(Source::detail(revision, condition, &result), Some(old));
    assert!(Source::read(revision, condition, &result).is_none());
}
