//! @brief 제조 규칙의 편집과 검사 이력을 각각 해당 저장 개정에 연결한다.

use super::{Error, MoveReceipt, Project, Result, RuleView, Section, Uuid, Value, canvas_scene, history, json, rows};
use crate::project::design_validation;

/// @brief 규칙의 표시 단위, 출처와 참조 목표를 같은 개정의 입력에서 구성한다.
fn record(document: &Value, id: &Value) -> Result<Value>
{
    let selection = json!({"section":"manufacturing_profile","record_id":id,"target_id":null,"parameter_id":null});
    let view = RuleView::new(document, &selection, Section::Manufacturing)?;
    let row = view.original.ok_or(Error::Integrity("저장 개정의 제조 규칙을 찾을 수 없습니다."))?;
    let fields = view.fields()?;
    let targets = rows(&document["targets"]).iter()
        .filter(|target| target["constraints"]["manufacturing_profile_id"] == row["id"])
        .map(|target| json!({"id":target["id"],"name":target["name"]})).collect::<Vec<_>>();
    Ok(json!({"id":row["id"],"name":row["name"],"version":row["version"],"fields":fields,"targets":targets}))
}

impl Project
{
    /// @brief 저장 제조 규칙의 버전·수량·출처와 해당 규칙을 참조하는 목표를 읽는다.
    pub fn desktop_saved_manufacturing(&self, expected: Uuid) -> Result<Value>
    {
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("제조 규칙을 조회할 저장 개정이 바뀌었습니다."));
        }
        let document = self.read_revision(expected)?;
        let records = Section::Manufacturing.records(&document).iter()
            .map(|row| record(&document, &row["id"])).collect::<Result<Vec<_>>>()?;
        Ok(json!({"revision_id":expected,"records":records}))
    }

    /// @brief 다시 계산하지 않고 검사 원문과 당시 범위가 지정한 제조 규칙 하나를 복원한다.
    pub fn desktop_saved_manufacturing_result(&self, report_id: &str) -> Result<(Value, Value)>
    {
        let (report, document) = self.read_rule_report(report_id, Some(history::Kind::Manufacturing))?;
        let profile = record(&document, &report["scope"]["manufacturing_profile_id"])?;
        Ok((report, profile))
    }

    /// @brief 저장 개정, 제조 규칙 하나와 지정 범위에서 기본 DRC 규칙별 판정을 계산한다.
    pub fn desktop_check_saved_manufacturing(&self, expected: Uuid, profile: Uuid, inclusion: &str) -> Result<Value>
    {
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("제조 규칙을 검사할 저장 개정이 바뀌었습니다."));
        }
        let document = self.read_revision(expected)?;
        let mut report = design_validation::check_manufacturing(&document, profile, inclusion)?;
        report["conductor_labels"] = json!(canvas_scene::labels(rows(&document["geometry"]))?);
        history::record(self, history::Kind::Manufacturing, &report)?;
        Ok(report)
    }

    /// @brief 기존 제조 규칙 또는 새 규칙의 기본 입력 서술자를 조회한다.
    pub fn desktop_manufacturing_edit_fields(&self, expected: Uuid, record: Option<Uuid>) -> Result<Vec<Value>>
    {
        self.manufacturing_fields(expected, record, false)
    }

    /// @brief 처음 열 때만 정확히 환산 가능한 표시값을 줄인다. 입력한 원문과 공개 서술자는 보존한다.
    pub fn desktop_manufacturing_draft_fields(&self, expected: Uuid, record: Option<Uuid>) -> Result<Vec<Value>>
    {
        self.manufacturing_fields(expected, record, true)
    }

    fn manufacturing_fields(&self, expected: Uuid, record: Option<Uuid>, compact: bool) -> Result<Vec<Value>>
    {
        self.check_rule_revision(expected)?;
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("미저장 변경을 저장한 뒤 제조 규칙을 편집하십시오."));
        }
        let document = self.read_revision(expected)?;
        let selection = json!({"section":"manufacturing_profile","record_id":record,"target_id":null,"parameter_id":null});
        let view = RuleView::new(&document, &selection, Section::Manufacturing)?;
        let mut fields = view.fields()?;
        if compact && let Some(original) = view.original
        {
            super::quantity_input::compact_manufacturing_fields(&mut fields, original);
        }
        Ok(fields)
    }

    /// @brief 제조 규칙 변경에 기존 수량 검증, 영수증과 개정 이력을 사용한다.
    pub fn apply_desktop_manufacturing(&mut self, expected: Uuid, record: Option<Uuid>, command: Uuid, values: &Value, reason: &str)
        -> Result<MoveReceipt>
    {
        let edit = json!({"selection":{"section":"manufacturing_profile","record_id":record,"target_id":null,"parameter_id":null},
            "operation":"set","reason":reason,"values":values});
        self.submit_desktop_rule_edit(expected, command, b"desktop.design.rules.manufacturing", &edit)
    }
}
