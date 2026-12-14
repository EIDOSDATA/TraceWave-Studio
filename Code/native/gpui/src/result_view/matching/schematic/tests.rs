//! @brief 실장 상태에 따른 기호와 결합 차단은 동일한 소자 순서를 따른다.

use super::{Symbol, missing, quantity};
use serde_json::json;

/// @brief 개방·미실장과 단락은 원래 종류나 원래 값이 남아 있더라도 해당 회로 상태로 그린다.
#[test]
fn matching_symbols_preserve_disconnected_states()
{
    assert_eq!(Symbol::read("R", "connected"), Some(Symbol::Resistor));
    assert_eq!(Symbol::read("L", "connected"), Some(Symbol::Inductor));
    assert_eq!(Symbol::read("C", "connected"), Some(Symbol::Capacitor));
    for kind in ["R", "L", "C"]
    {
        assert_eq!(Symbol::read(kind, "open"), Some(Symbol::Open));
        assert_eq!(Symbol::read(kind, "short"), Some(Symbol::Short));
        assert_eq!(Symbol::read(kind, "dnp"), Some(Symbol::NotFitted));
    }
    assert_eq!(Symbol::read("X", "connected"), None);
    assert_eq!(Symbol::read("R", "other"), None);
}

/// @brief 미실장 소자의 미정값은 허용하고 연결한 소자의 미정값은 결합 전에 차단한다.
#[test]
fn matching_blocker_distinguishes_missing_from_dnp()
{
    let mut parts = vec![
        json!({"state":"connected","value":{"value_si":75.0},"value_text":"0.075","value_unit":"kohm"}),
        json!({"state":"dnp","value":{"value_si":null},"value_text":"","value_unit":"pF"}),
        json!({"state":"short","value":{"value_si":null}}),
        json!({"state":"open","value":{"value_si":null}}),
    ];
    let original = parts.clone();
    assert_eq!(missing(&parts), None);
    assert_eq!(quantity(&parts[0]), "0.075 kohm");
    assert_eq!(quantity(&parts[1]), "미정 · pF");
    assert_eq!(parts, original);
    parts[1]["state"] = json!("connected");
    assert_eq!(missing(&parts), Some(1));
    assert_eq!(quantity(&parts[2]), "입력 조합 중");
}
