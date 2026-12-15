//! @brief 매개변수 경계의 차원과 단위, 원문 출처 및 저장 후 판정을 검증한다.

use super::*;

const PARAMETER: Uuid = Uuid::from_u128(2301);
const REASON: &str = "시안 23 한계 검토";

/// @brief 기존 S11과 독립 목표를 둔 설계에서 매개변수 하나의 조건만 바꾼다.
fn prepared(path: &Path, dimension: &str, unit: &str, value: f64) -> (Project, Uuid)
{
    let mut document = initial();
    document["parameters"][PARAMETER.to_string()] = json!({
        "id": PARAMETER, "name": "설계값",
        "quantity":
        {
            "value_si": value, "dimension": dimension, "display_unit": unit,
            "status": "user_entered", "source_refs": ["설계 원문"]
        }
    });
    with_target(path, &document)
}

/// @brief 같은 규칙의 다른 매개변수 행을 잘못 택하지 않도록 대상 ID까지 대조한다.
fn check<'a>(report: &'a Value, target: Uuid, rule: &str) -> &'a Value
{
    super::check(report, rule, json!([target, PARAMETER]))
}

/// @brief 두 한계와 평가값이 9 µm로 같을 때 환산 순서만으로 하한 위반이 생기면 안 된다.
#[test]
fn identical_length_bounds_reopen_and_replay()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("경계 일치");
    let (mut project, target) = prepared(&path, "length", "um", 9e-6);
    let first = project.head();
    let source = project.read_revision(first).unwrap();
    let edit = json!({
        "minimum.mode":"value", "minimum.value":"9",
        "maximum.mode":"value", "maximum.value":"9",
    });
    let command = Uuid::new_v4();
    let receipt = project.apply_desktop_parameter_constraint(first, target, PARAMETER, command, &edit, REASON).unwrap();
    let revision = receipt.new_revision;
    assert_eq!(project.saved_revision(), first);
    assert_eq!(receipt.changed_ids, vec![target]);
    project.save(revision).unwrap();
    drop(project);
    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.apply_desktop_parameter_constraint(first, target, PARAMETER, command, &edit, REASON).unwrap(), receipt);
    let report = project.desktop_check_saved_target_constraints(revision, target).unwrap();
    for key in ["parameter_minimum", "parameter_maximum"]
    {
        let row = check(&report, target, key);
        assert_eq!(row["status"], "passed", "{row}");
        assert_eq!(row["unit"], "mm");
        assert_eq!(row["measured"], row["limit"]);
        assert_eq!(row["source_refs"], json!([format!("사용자 변경 사유: {REASON}")]));
    }
    let display = json!({"minimum.unit":"mm"});
    let receipt = project.apply_desktop_parameter_constraint(
        revision, target, PARAMETER, Uuid::new_v4(), &display, "표시 단위만 변경").unwrap();
    project.save(receipt.new_revision).unwrap();
    let updated = project.read_revision(receipt.new_revision).unwrap();
    let limit = &updated["targets"][0]["constraints"]["parameter_bounds"][0]["minimum"];
    assert_eq!(limit["value_si"], 9e-6);
    assert_eq!(limit["display_unit"], "mm");
    assert_eq!(limit["source_refs"], json!([format!("사용자 변경 사유: {REASON}")]));
    assert_eq!(updated["parameters"], source["parameters"]);
    assert_eq!(updated["extensions"], source["extensions"]);
    assert_eq!(project.read_revision(first).unwrap(), source);
    assert!(project.desktop_check_saved_target_constraints(revision, target).is_err());
}

/// @brief 단위가 다른 하한·상한은 SI로 비교하고 거절된 편집은 이력을 만들지 않는다.
#[test]
fn incompatible_or_inverted_bounds_leave_no_edit()
{
    let root = tempfile::tempdir().unwrap();
    let (mut project, target) = prepared(&root.path().join("제약 검토"), "length", "mm", 0.001);
    let first = project.head();
    let undo = project.history_status().undo_count;
    for edit in [
        json!({"minimum.mode":"value","minimum.value":"1","maximum.mode":"value","maximum.unit":"um","maximum.value":"999"}),
        json!({"minimum.mode":"value","minimum.value":"1","minimum.unit":"GHz"}),
        json!({"maximum.mode":"missing","maximum.value":"2"}),
        json!({"integer":true}),
    ]
    {
        assert!(project.apply_desktop_parameter_constraint(
            first, target, PARAMETER, Uuid::new_v4(), &edit, REASON).is_err());
    }
    assert_eq!(project.saved_revision(), first);
    assert_eq!(project.head(), first);
    assert_eq!(project.history_status().undo_count, undo);
}

/// @brief 미정 하한과 적용하지 않는 상한을 구분하고 정수 조건을 독립 판정한다.
#[test]
fn integer_and_unknown_limits_are_independent()
{
    for (value, status) in [(2.5, "failed"), (3.0, "passed")]
    {
        let root = tempfile::tempdir().unwrap();
        let (mut project, target) = prepared(&root.path().join("정수 개수"), "dimensionless", "1", value);
        let changes = json!({"integer":true,"minimum.mode":"missing","maximum.mode":"not_applicable"});
        let receipt = project.apply_desktop_parameter_constraint(
            project.head(), target, PARAMETER, Uuid::new_v4(), &changes, REASON).unwrap();
        project.save(receipt.new_revision).unwrap();
        let report = project.desktop_check_saved_target_constraints(receipt.new_revision, target).unwrap();
        assert_eq!(check(&report, target, "parameter_minimum")["status"], "not_evaluated");
        assert_eq!(check(&report, target, "parameter_maximum")["status"], "not_applicable");
        assert_eq!(check(&report, target, "parameter_integer")["status"], status);
    }
}

/// @brief 단위가 다른 두 한계를 저장해도 원래 SI 수량으로 교정 여부를 판정한다.
#[test]
fn parameter_editor_retains_exact_saved_limits_for_mixed_units()
{
    let root = tempfile::tempdir().unwrap();
    let (mut project, target) = prepared(&root.path().join("다른 한계 단위"), "length", "mm", 0.001);
    let first = project.head();
    let before = project.history_status().undo_count;
    let read = project.desktop_saved_target_parameter_constraints(first, target, Some(PARAMETER)).unwrap();
    assert_eq!(read["selection"]["limits_si"], json!({"minimum":null, "maximum":null}));
    let values = json!({
        "minimum.mode":"value", "minimum.value":"1", "maximum.mode":"value",
        "maximum.unit":"um", "maximum.value":"1250",
    });
    let receipt = project.apply_desktop_parameter_constraint(first, target, PARAMETER,
        Uuid::new_v4(), &values, REASON).unwrap();
    project.save(receipt.new_revision).unwrap();
    let saved = project.read_revision(receipt.new_revision).unwrap();
    let report = project.desktop_saved_target_parameter_constraints(receipt.new_revision, target, Some(PARAMETER)).unwrap();
    let source = &saved["targets"][0]["constraints"]["parameter_bounds"][0];
    let limits = &report["selection"]["limits_si"];
    for key in ["minimum", "maximum"]
    {
        assert_eq!(limits[key], source[key]["value_si"]);
    }
    let upper = limits["maximum"].as_f64().unwrap();
    let lower = Project::desktop_parameter_bound_si("1.25", "mm", "length").unwrap();
    Project::check_desktop_parameter_order(lower, upper).unwrap();
    let over = Project::desktop_parameter_bound_si("1.251", "mm", "length").unwrap();
    assert!(Project::check_desktop_parameter_order(over, upper).is_err());
    assert_eq!(project.head(), receipt.new_revision);
    assert_eq!(project.history_status().undo_count, before + 1);
}

/// @brief 매개변수 경계는 기판 치수와 다르게 음수·영을 허용하고 수량 차원을 확인한다.
#[test]
fn parameter_bounds_accept_signed_values_but_require_matching_dimensions()
{
    let negative = Project::desktop_parameter_bound_si("-1_0", "1", "dimensionless").unwrap();
    assert_eq!(negative, -10.0);
    Project::check_desktop_parameter_order(negative, 0.0).unwrap();
    Project::check_desktop_parameter_order(0.0, 0.0).unwrap();
    assert!(Project::desktop_parameter_bound_si("1", "GHz", "length").is_err());
    assert!(Project::desktop_parameter_bound_si("1e308", "GHz", "frequency").is_err());
    assert!(Project::check_desktop_parameter_order(f64::NAN, 1.0).is_err());
}
