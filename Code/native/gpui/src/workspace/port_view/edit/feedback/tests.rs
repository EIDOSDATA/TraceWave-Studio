//! @brief 저장 개정의 절대 경로와 입력 변환 중 상대 경로를 잘못된 급전에 연결하지 않는지 확인한다.

use super::{Error, Uuid, locate, path};
use serde_json::json;

/// @brief 코어가 돌려준 급전 ID와 입력 경로를 함께 검사한다.
#[test]
fn only_selected_port_or_local_numeric_conversion_can_request_focus()
{
    let id = Uuid::new_v4();
    let make = |code, field: String| Error::Diagnostic
    {
        code, message: "시험용 진단", details: json!({"field_path": field}),
    };
    let original = make("E_SCHEMA", format!("ports.{id}.resistance"));
    assert_eq!(path(&original, id), Some("resistance"));
    assert_eq!(path(&original, Uuid::new_v4()), None);
    assert_eq!(path(&make("E_UNIT", "validity_hz.max.value".into()), id), Some("validity_hz.max"));
    assert_eq!(path(&make("E_SCHEMA", "resistance.value".into()), id), None);
    assert_eq!(path(&Error::Schema("위치 없음"), id), None);
}

/// @brief 같은 두 끝점과 뒤집힌 대역은 그룹 내에서 직접 편집할 수 있는 첫 항목만 선택한다.
#[test]
fn focus_stays_inside_the_reported_group_and_skips_parameter_references()
{
    assert_eq!(locate("validity_hz", false, |_| true), Some(1));
    assert_eq!(locate("validity_hz", false, |i| i == 2), Some(2));
    assert_eq!(locate("validity_hz", false, |i| i == 0), None);
    assert_eq!(locate("reference_plane", false, |_| true), Some(3));
    assert_eq!(locate("excitation_box", true, |_| true), Some(3));
    assert_eq!(locate("excitation_box", true, |i| i == 1), Some(1));
    assert_eq!(locate("excitation_box.stop[2]", true, |_| true), Some(5));
    assert_eq!(locate("excitation_box.stop.2", true, |_| true), Some(5));
    assert_eq!(locate("excitation_box.stop.2", true, |i| i != 5), None);
    assert_eq!(locate("excitation_box.stop.2", false, |_| true), None);
    assert_eq!(locate("resistance", true, |_| true), None);
    assert_eq!(locate("ports.other.resistance", false, |_| true), None);
}
