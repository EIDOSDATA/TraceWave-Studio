//! @brief 같은 반환을 공유하는 급전에서 EM 제외와 도체 참조 부재를 구분한다.

use super::{FIRST, P1, P2, RETURN, SECOND, two_ports};
use crate::project::design_validation::{self, DesignPurpose};
use crate::{Project, Result};
use serde_json::{Value, json};
use uuid::Uuid;

mod recorded;

/// @brief 현재 포트의 단자 관련 차단만 골라서 한 건으로 묶였는지 확인한다.
fn terminal_issue(report: &Value) -> &Value
{
    let mut issues = report["diagnostics"].as_array().unwrap().iter().filter(|issue| issue["code"] == "E_PORT");
    let issue = issues.next().unwrap();
    assert!(issues.next().is_none());
    issue
}

/// @brief 반환만 제외된 포트와 양단이 제외된 포트를 함께 검사해 공개 경로·개수와 선택 포트의 근거를 대조한다.
#[test]
fn shared_return_keeps_each_port_and_public_summary_separate() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let mut document = two_ports();
    for row in document["geometry"].as_array_mut().unwrap()
    {
        row["include_in_em"] = json!(row["id"] == json!(FIRST));
    }
    let project = Project::create(&folder.path().join("공유 반환"), &document)?;
    let public = design_validation::validate(&document, DesignPurpose::Em)?;
    let issues = public["diagnostics"].as_array().unwrap().iter()
        .filter(|row| row["code"] == "E_PORT").collect::<Vec<_>>();
    assert_eq!(issues.len(), 2);
    for port in [P1, P2]
    {
        let prefix = format!("ports.{port}");
        let stored = issues.iter().find(|issue| issue["details"]["field_path"] == prefix).unwrap();
        assert_eq!(stored["field_paths"], json!([prefix]));
        assert_eq!(stored["entity_ids"], json!([]));
        let saved = project.desktop_check_saved_port_input(project.head(), port)?;
        assert_eq!(saved["project_diagnostic_count"], public["diagnostic_count"]);
        let issue = terminal_issue(&saved);
        assert_eq!(issue["details"], stored["details"]);
        assert_eq!(issue["message_ko"], stored["message_ko"]);
        let mut paths = vec![prefix.clone()];
        if port == P2
        {
            paths.push(format!("{prefix}.positive_geometry_id"));
            paths.push(format!("geometry.{SECOND}.include_in_em"));
            assert_eq!(issue["entity_ids"], json!([SECOND, RETURN]));
        }
        else
        {
            assert_eq!(issue["entity_ids"], json!([RETURN]));
        }
        paths.push(format!("{prefix}.reference_geometry_id"));
        paths.push(format!("geometry.{RETURN}.include_in_em"));
        assert_eq!(issue["field_paths"], json!(paths));
    }
    Ok(())
}

/// @brief 없는 단자 도체를 EM에서 제외한 실재 객체처럼 열지 않는다.
#[test]
fn missing_reference_has_an_input_but_no_geometry_location() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let mut document = two_ports();
    document["ports"][0]["reference_geometry_id"] = json!(Uuid::from_u128(75));
    let project = Project::create(&folder.path().join("없는 도체"), &document)?;
    let report = project.desktop_check_saved_port_input(project.head(), P1)?;
    let issue = terminal_issue(&report);
    assert_eq!(issue["field_paths"], json!([format!("ports.{P1}"), format!("ports.{P1}.reference_geometry_id")]));
    assert_eq!(issue["entity_ids"], json!([]));
    Ok(())
}
