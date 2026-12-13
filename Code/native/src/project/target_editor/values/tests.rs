//! @brief 직접 입력한 목표를 정정하고 적용할 때 저장 기준과 개정 충돌을 검증한다.

mod recorded;
mod units;

use super::number;
use crate::{Error, Project};
use serde_json::{Value, json};
use std::fs;
use uuid::Uuid;

/// @brief 목표 표시 자료에서 요청한 필드의 원래 값을 읽는다.
fn field<'a>(report: &'a Value, key: &str) -> &'a Value
{
    let fields = report["selection"]["fields"].as_array().unwrap();
    &fields.iter().find(|row| row["key"] == key).unwrap()["value"]
}

/// @brief 입력 오류가 다른 필드의 값이나 전체 양식 오류로 보고되지 않는지 검사한다.
fn assert_unit_error(error: Error, field_path: &str)
{
    let Error::Diagnostic { code, details, .. } = error
    else
    {
        panic!("입력 필드 진단이 필요합니다.");
    };
    assert_eq!(code, "E_UNIT");
    assert_eq!(details["field_path"], field_path);
}

/// @brief 지수부의 숫자만으로 정확한 0이나 표현 가능한 최소 양수를 거부하지 않는다.
#[test]
fn direct_input_distinguishes_zero_from_underflow()
{
    let key = "criteria.s11_db.value";
    for input in ["0", " -0.00e-400 ", "+0.000E+999"]
    {
        assert_eq!(number(&json!(input), key).unwrap(), 0.0);
    }
    assert_eq!(number(&json!("5e-324"), key).unwrap(), f64::from_bits(1));
    assert_eq!(number(&json!("-1E1"), key).unwrap(), -10.0);
    for input in ["-1e-400", " 1.25E-500 ", "NaN", "1e999"]
    {
        assert_unit_error(number(&json!(input), key).unwrap_err(), key);
    }
}

/// @brief 거부된 초안은 개정을 만들지 않고 적용 뒤의 오래된 편집과 저장은 모두 충돌해야 한다.
#[test]
fn corrected_target_is_saved_once_and_stale_edits_preserve_it()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("미적용 목표");
    let initial = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json")).unwrap();
    let mut project = Project::create(&path, &initial).unwrap();
    let values = json!({
        "name":"직접 입력 목표", "sampling.kind":"linear", "sampling.count":"7",
        "band.start.mode":"value", "band.start.value":"2", "band.start.unit":"GHz",
        "band.end.mode":"value", "band.end.value":"4", "band.end.unit":"GHz"
    });
    let created = project.create_desktop_target(project.head(), Uuid::new_v4(), None, &values, "초기 목표").unwrap();
    let target: Uuid = serde_json::from_value(created["target_id"].clone()).unwrap();
    let base = project.head();
    project.save(base).unwrap();
    let count = project.revision_ids().count();
    let state = path.join("state.json");
    let before = fs::read(&state).unwrap();
    let command = Uuid::new_v4();
    let mut draft = json!({"criteria.s11_db.mode":"value", "criteria.s11_db.value":"-1e-400"});
    let error = project.apply_desktop_target_edit(base, target, command, &draft, "직접 입력").unwrap_err();
    assert_unit_error(error, "criteria.s11_db.value");
    let angle = json!({"observation.theta_deg":"1E-400"});
    let error = project.apply_desktop_target_edit(base, target, command, &angle, "관측각 입력").unwrap_err();
    assert_unit_error(error, "observation.theta_deg");
    assert_eq!(project.head(), base);
    assert_eq!(project.saved_revision(), base);
    assert_eq!(project.revision_ids().count(), count);
    assert_eq!(fs::read(&state).unwrap(), before);

    draft["criteria.s11_db.value"] = json!("-1E1");
    project.apply_desktop_target_edit(base, target, command, &draft, "직접 입력").unwrap();
    let applied = project.head();
    assert_ne!(applied, base);
    let saved = project.desktop_saved_target(Some(target)).unwrap();
    assert_eq!(saved["revision_id"], json!(base));
    assert_eq!(field(&saved, "criteria.s11_db.mode"), "absent");
    let pending = fs::read(&state).unwrap();
    let stale = json!({"criteria.s11_db.mode":"value", "criteria.s11_db.value":"-11"});
    let error = project.apply_desktop_target_edit(base, target, Uuid::new_v4(), &stale, "오래된 입력").unwrap_err();
    assert!(matches!(error, Error::Conflict(_)));
    assert!(matches!(project.save(base), Err(Error::Conflict(_))));
    assert_eq!(project.head(), applied);
    assert_eq!(project.saved_revision(), base);
    assert_eq!(fs::read(&state).unwrap(), pending);

    project.save(applied).unwrap();
    drop(project);
    let project = Project::open(&path).unwrap();
    assert_eq!(project.head(), applied);
    assert_eq!(project.saved_revision(), applied);
    assert_eq!(project.revision_ids().count(), count + 1);
    let saved = project.desktop_saved_target(Some(target)).unwrap();
    assert_eq!(saved["selection"]["id"], json!(target));
    assert_eq!(field(&saved, "criteria.s11_db.mode"), "value");
    assert_eq!(field(&saved, "criteria.s11_db.status"), "user_entered");
    assert_eq!(field(&saved, "criteria.s11_db.source_refs"), &json!(["사용자 변경 사유: 직접 입력"]));
    assert_eq!(field(&saved, "criteria.s11_db.value").as_str().unwrap().parse::<f64>().unwrap(), -10.0);
}
