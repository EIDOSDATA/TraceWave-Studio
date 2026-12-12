//! @brief 436의 선폭과 금지 영역 원본에서 문제 위치와 재검사의 개정 경계를 확인한다.

use super::{problem, rows};
use crate::project::recorded_fixture::open_copy;
use crate::{DesktopRuleInput, Project};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use uuid::Uuid;

const LINE: &str = "0c074183-4041-4d9b-ba05-c0425841203a";

/// @brief 원본의 상태 해시를 검증한 뒤 같은 폴더 구조의 임시 사본만 연다.
fn recording(base: &Path, name: &str, digest: &str) -> Project
{
    fs::create_dir(base.join(name)).unwrap();
    open_copy("TRACEWAVE_P10", base, &format!("{name}/Rust"), digest)
}

/// @brief 제조 한계 경로와 도체 UUID를 구분하고 미정 해소 뒤의 실제 선폭과 제한을 대조한다.
fn width_limit(project: &Project, purpose: &str) -> Value
{
    let report = project.desktop_design_problems(purpose).unwrap();
    assert_eq!(report["blocking_count"], 3);
    assert_eq!(report["not_evaluated_count"], 5);
    let row = rows(&report["diagnostics"]).iter().find(|row| row["details"]["rule"] == "minimum_width").unwrap();
    assert_eq!(row["entity_ids"], json!([LINE]));
    assert_eq!(row["details"]["measured"].as_f64(), Some(0.7));
    assert_eq!(row["details"]["limit"].as_f64(), Some(0.8));
    let document = project.read_revision(project.head()).unwrap();
    let input = DesktopRuleInput::from_path(&document, row["field_paths"][0].as_str().unwrap()).unwrap();
    assert_eq!(input.field(), "minimum_width");
    assert!(!project.desktop_rule_quantity_fields(project.head(), input).unwrap().is_empty());
    report
}

/// @brief 미정 개정부터 별도로 편집해 저장 전 검사와 재열기, 이전 검사 거절을 확인한다.
#[test]
#[ignore = "TRACEWAVE_P10에 436 도체 폭 검수 사본이 필요합니다."]
fn approved_missing_width_changes_location_only_after_a_new_inspection()
{
    let folder = tempfile::tempdir().unwrap();
    let approved = recording(folder.path(), "도체 폭 검수",
        "ab11583b1bf609929a8da142273a092ef48bc5feebc4cf68428d9695d3b30a56");
    let old = Uuid::parse_str("e34f60d5-8c09-4da1-81cd-492c14988fad").unwrap();
    let line = Uuid::parse_str(LINE).unwrap();
    let document = approved.read_revision(old).unwrap();
    let path = folder.path().join("선폭 독립 검토");
    let mut project = Project::create(&path, &document).unwrap();
    let prior = project.desktop_design_problems("step").unwrap();
    assert_eq!(prior["blocking_count"], 2);
    assert_eq!(prior["not_evaluated_count"], 8);
    let width = problem(&prior, &format!("geometry.{LINE}.width"));
    assert_eq!(width["code"], "E_SCHEMA");
    assert_eq!(width["entity_ids"], json!([LINE]));
    let values = json!({"width.mode":"value", "width.value":"0.7"});
    let command = Uuid::new_v4();
    let next = project.apply_geometry_properties(old, line, command, &values).unwrap().new_revision;
    assert_eq!(project.saved_revision(), old);
    assert!(project.geometry_property_fields(old, line).is_err());
    let checked = width_limit(&project, "step");
    assert_eq!(prior["revision_id"], json!(old));
    assert_eq!(checked["revision_id"], json!(next));
    assert_ne!(prior["revision_hash"], checked["revision_hash"]);
    project.save(next).unwrap();
    drop(project);
    let mut reopened = Project::open(&path).unwrap();
    assert_eq!(reopened.apply_geometry_properties(old, line, command, &values).unwrap().new_revision, next);
    assert_eq!(reopened.read_revision(old).unwrap(), document);
    assert_eq!(reopened.saved_revision(), next);
    assert_eq!(reopened.edit_receipts().count(), 1);
    assert_eq!(width_limit(&reopened, "step"), checked);
    let accepted = width_limit(&approved, "em");
    assert_eq!(accepted["revision_id"], "b67ca4cf-e12d-47b9-90e9-c3a479f9b568");
    assert_eq!(width_limit(&reopened, "em")["conductor_labels"], accepted["conductor_labels"]);
    assert!(reopened.state.jobs.is_empty());
}

/// @brief 금지 영역의 원래 객체 순서와 위치 좌표를 유지하고 실제 도체 이름만 가져온다.
#[test]
#[ignore = "TRACEWAVE_P10에 436 금지영역 검수 사본이 필요합니다."]
fn approved_keepout_keeps_the_rule_and_its_conductor_distinct()
{
    let folder = tempfile::tempdir().unwrap();
    let project = recording(folder.path(), "금지영역 검수",
        "1e00eefdf310fd1d59b925c155d3679ee537ebd0656a1aaf9e8cc66271093121");
    let state = fs::read(project.root.join("state.json")).unwrap();
    let report = project.desktop_design_problems("geometry").unwrap();
    assert_eq!(report["revision_id"], "133fc313-7e2e-42ea-aa01-5349a742e782");
    let identity = "5b05d55b-f9e4-4c98-a3e6-429ca27febd8";
    let row = rows(&report["diagnostics"]).iter().find(|row|
    {
        row["details"]["rule"] == "pcb_keepout" && row["entity_ids"][1] == identity
    }).unwrap();
    assert_eq!(row["entity_ids"], row["details"]["object_ids"]);
    let keepout = row["entity_ids"][0].as_str().unwrap();
    assert_eq!(row["field_paths"], json!([format!("pcb.keepouts.{keepout}")]));
    assert_eq!(rows(&row["details"]["location_mm"]).len(), 2);
    assert_eq!(report["conductor_labels"][identity], "선 02");
    assert!(report["conductor_labels"].get(keepout).is_none());
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
    assert!(project.state.jobs.is_empty());
}
