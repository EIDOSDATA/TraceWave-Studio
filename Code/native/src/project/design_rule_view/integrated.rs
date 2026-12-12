//! @brief 통합 검사의 판정 근거와 편집 경로를 검사에 사용한 개정에서만 구성한다.

use super::{BTreeMap, DesktopRuleInput, Error, Project, Result, Uuid, Value, canvas_scene, history, json, rows};
use crate::project::{contact_graph, design_validation};

/// @brief 잘린 검사 표에 포함되지 않은 위반도 문제 목록에서 찾아 편집 경로를 연결한다.
fn inputs(document: &Value, report: &Value) -> BTreeMap<String, DesktopRuleInput>
{
    rows(&report["issues"]).iter().chain(rows(&report["checks"])).filter_map(|row|
    {
        let id = row["id"].as_str()?;
        let input = rows(&row["field_paths"]).iter().filter_map(Value::as_str)
            .find_map(|path| DesktopRuleInput::from_path(document, path))?;
        Some((id.to_owned(), input))
    }).collect()
}

impl Project
{
    /// @brief 통합 결과 표에 사용할 저장 개정 검사와 그 개정의 객체 이름을 읽는다.
    pub fn desktop_check_saved_design_rules(&self, expected: Uuid, target: Option<Uuid>, inclusion: &str)
        -> Result<(Value, BTreeMap<String, DesktopRuleInput>)>
    {
        self.check_rule_revision(expected)?;
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("설계 규칙을 검사하기 전에 현재 개정을 저장하십시오."));
        }
        let document = self.read_revision(expected)?;
        let targets = target.map(|id| [id]);
        let mut report = design_validation::check_rules(&document, &json!({
            "inclusion":inclusion,"target_ids":targets,"manufacturing_profile_id":null,
        }))?;
        let conductors = canvas_scene::labels(rows(&document["geometry"]))?;
        let mut objects = conductors.clone();
        for object in rows(&document["targets"]).iter().chain(document["parameters"].as_object().into_iter()
            .flat_map(|table| table.values())).chain(std::iter::once(&document["board"]))
        {
            if let (Some(id), Some(name)) = (object["id"].as_str(), object["name"].as_str())
            {
                objects.insert(id.to_owned(), name.to_owned());
            }
        }
        report["conductor_labels"] = json!(conductors);
        report["object_labels"] = json!(objects);
        report["connection_evidence"] = contact_graph::connections(&document, &report["connectivity"])?;
        history::record(self, history::Kind::Integrated, &report)?;
        let fields = inputs(&document, &report);
        Ok((report, fields))
    }

    /// @brief 저장 당시의 이름과 수량 경로를 되살린다. 과거 보고서를 현재 개정에 적용하지 않는다.
    pub fn desktop_saved_rule_results(&self, report_id: &str) -> Result<(Value, BTreeMap<String, DesktopRuleInput>)>
    {
        let (report, document) = self.read_rule_report(report_id, Some(history::Kind::Integrated))?;
        let fields = inputs(&document, &report);
        Ok((report, fields))
    }
}
