//! @brief P10의 도체 경로, 입력 소유와 검사 시점의 이름을 확인한다.

mod recorded;

use super::{attach_locations, rows};
use crate::project::design_validation::{DesignPurpose, validate};
use crate::{Error, Project, canonical_hash};
use serde_json::{Value, json};
use uuid::Uuid;

const LINE: Uuid = Uuid::from_u128(3);

/// @brief 공개 검사와 데스크톱 검사가 같은 개정에서 출발하도록 이전 S11이 남은 기판을 읽는다.
fn initial() -> Value
{
    serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json")).unwrap()
}

/// @brief 같은 개정의 차단 진단에서 원래 입력 경로로 한 행을 고른다.
fn problem<'a>(report: &'a Value, path: &str) -> &'a Value
{
    rows(&report["diagnostics"]).iter().find(|row| row["details"]["field_path"] == path).unwrap()
}

/// @brief 직접 입력란이 없는 미정 네트도 도체로 연결하고 공통 입력과 공개 진단은 바꾸지 않는다.
#[test]
fn missing_net_points_to_its_conductor_only_in_the_desktop_report()
{
    let folder = tempfile::tempdir().unwrap();
    let source = initial();
    let project = Project::create(&folder.path().join("네트 미정"), &source).unwrap();
    let path = format!("geometry.{LINE}.net_id");
    let public = validate(&source, DesignPurpose::Em).unwrap();
    let report = project.desktop_design_problems("em").unwrap();
    assert_eq!(report["revision_hash"], canonical_hash(&source).unwrap());
    assert_eq!(report["blocking_count"], public["diagnostic_count"]);
    assert_eq!(problem(&public, &path)["entity_ids"], json!([]));
    assert_eq!(problem(&report, &path)["entity_ids"], json!([LINE]));
    assert_eq!(problem(&report, "ports")["entity_ids"], json!([]));
    assert_eq!(report["conductor_labels"][LINE.to_string()], "선 01");
    assert_eq!(validate(&source, DesignPurpose::Em).unwrap(), public);
    assert_eq!(project.edit_receipts().count(), 0);
}

/// @brief 제외된 도체는 범위에 맞게 건너뛰고 참조 수량도 도체 위치만 연결한다.
#[test]
fn geometry_paths_use_the_selected_scope_and_preserve_parameter_references()
{
    let folder = tempfile::tempdir().unwrap();
    let mut document = initial();
    let parameter = Uuid::from_u128(70);
    let missing = json!({"dimension":"length","display_unit":"mm","value_si":null,"status":"missing","source_refs":[]});
    document["parameters"][parameter.to_string()] = json!({"id":parameter, "name":"폭", "quantity":missing});
    let line = &mut document["geometry"][0];
    line["width"] = json!({"parameter_id":parameter});
    line["start"][1] = missing;
    line["include_in_export"] = json!(false);
    let project = Project::create(&folder.path().join("검사 범위"), &document).unwrap();
    for purpose in ["geometry", "em"]
    {
        let report = project.desktop_design_problems(purpose).unwrap();
        for field in ["width", "start[1]"]
        {
            let row = problem(&report, &format!("geometry.{LINE}.{field}"));
            assert_eq!(row["entity_ids"], json!([LINE]));
            assert_eq!(row["code"], "E_SCHEMA");
        }
    }
    let excluded = project.desktop_design_problems("step").unwrap();
    assert_eq!(problem(&excluded, "geometry")["entity_ids"], json!([]));
    assert_eq!(excluded["conductor_labels"], json!({}));
    assert_eq!(project.read_revision(project.head()).unwrap(), document);
}

/// @brief 미저장 이름 변경 뒤 이전 대상 이름을 덮어쓰거나 이전 검사로 현재 입력을 열지 않는다.
#[test]
fn location_names_remain_bound_to_the_inspected_revision()
{
    let folder = tempfile::tempdir().unwrap();
    let mut project = Project::create(&folder.path().join("위치 보존"), &initial()).unwrap();
    let old = project.head();
    let mut previous = project.desktop_design_problems("em").unwrap();
    let receipt = project.apply_desktop_object_name(old, Uuid::new_v4(), "geometry", LINE, "급전선").unwrap();
    let current = project.desktop_design_problems("em").unwrap();
    assert_eq!(project.saved_revision(), old);
    assert_eq!(current["revision_id"], json!(receipt.new_revision));
    assert_eq!(current["conductor_labels"][LINE.to_string()], "급전선");
    assert!(matches!(attach_locations(&project.read_revision(project.head()).unwrap(), &mut previous),
        Err(Error::Conflict(_))));
    assert!(project.geometry_property_fields(old, LINE).is_err());
    assert_eq!(previous["revision_id"], json!(old));
    assert_eq!(previous["conductor_labels"][LINE.to_string()], "선 01");
    assert_ne!(current["revision_hash"], previous["revision_hash"]);
}
