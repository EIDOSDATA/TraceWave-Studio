//! @brief 설치 시나리오에 결합한 명시 입력을 검토하고 한 번의 물리 구성 변경으로 게시한다.
//! @details 조건은 설계 기록이다. 재료, 실측 근거, 외부 물체의 좌표나 해석 설정으로 변환하지 않는다.

use super::{KEY, Section, SetupUpdate, add_source, identity, invalidation, model, record, replace, text, validate};
use crate::project::{PublicEdit, PublicRequest};
use crate::{Error, MoveReceipt, Project, Result, canonical_hash};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

pub(crate) mod archive;
mod edit;
mod storage;
mod validation;
#[cfg(test)]
mod tests;

pub(crate) use edit::prepare;
pub(crate) use storage::{store, validate_extension};
pub(crate) use validation::validate_scenario;
use validation::check_value;

pub(crate) const EXTENSION: &str = "tracewave.installation_conditions";
const CONDITIONS: &str = "installation_conditions";
const FIELDS: [(&str, &str, Option<&str>); 6] = [
    ("environment", "주변 환경", None),
    ("orientation", "설치 방향", None),
    ("temperature", "주변 온도", Some("degC")),
    ("humidity", "습도", Some("%")),
    ("fabrication_mounting", "제작 / 급전 실장 조건", None),
    ("measurement_calibration", "측정 / 교정 조건", None),
];

/// @brief 저장된 원문을 바꾸지 않고 필요한 항목에 한해 누락을 구분한다.
fn review(document: &Value, scenario: Uuid, required: &[&str]) -> Result<Value>
{
    for key in required
    {
        if !FIELDS.iter().any(|field| field.0 == *key)
        {
            return Err(Error::Schema("검사할 설치 조건을 확인하십시오."));
        }
    }
    let setup = model(document)?;
    let row = storage::scenario_record(document, &setup, scenario)?;
    let mut fields = Vec::new();
    let mut missing = Vec::new();
    let mut missing_required = Vec::new();
    for (key, label, unit) in FIELDS
    {
        let entry = &row[CONDITIONS][key];
        let value = &entry["value"];
        if value.is_null()
        {
            missing.push(key);
            if required.contains(&key)
            {
                missing_required.push(key);
            }
        }
        let status = if value.is_null()
        {
            "missing"
        }
        else
        {
            "user_entered"
        };
        fields.push(json!({
            "key": key, "label": label, "unit": unit, "value": value, "status": status,
            "source_refs": entry.get("source_refs").cloned().unwrap_or_else(|| json!([])),
        }));
    }
    Ok(json!({
        "revision_id": document["revision_id"], "record_id": scenario,
        "active_scenario_id": setup["active_scenario_id"], "name": row["name"],
        "source_refs": row["source_refs"], "fields": fields, "missing": missing,
        "missing_required": missing_required, "condition_status": "project_conditions_unconfirmed",
    }))
}

impl Project
{
    /// @brief 지정한 불변 개정의 설치 조건을 조회한다. 필요한 항목은 연산이 명시한다.
    pub fn desktop_installation_conditions(&self, revision: Uuid, scenario: Uuid, required: &[&str]) -> Result<Value>
    {
        review(&self.read_revision(revision)?, scenario, required)
    }

    /// @brief 현재 개정의 사본만 수정한다. 미정 조건을 포함한 상태도 검토할 수 있다.
    pub fn preview_desktop_installation_conditions(
        &self,
        expected: Uuid,
        scenario: Uuid,
        changes: &Value,
        reason: &str,
        required: &[&str],
    ) -> Result<Value>
    {
        if self.head() != expected
        {
            return Err(Error::Conflict("현재 개정에서 설치 조건을 다시 검토하십시오."));
        }
        let input = json!({"record_id": scenario, "changes": changes, "reason": reason});
        let update = prepare(&self.read_revision(expected)?, &input)?;
        review(&update.document, scenario, required)
    }

    /// @brief 검토한 요청을 기존 물리 구성 이력으로 한 번 게시한다. 저장 기준점은 별도로 갱신한다.
    /// @details 동일 명령 재전송은 현재 개정 검사보다 먼저 공통 기록자의 영수증을 확인한다.
    pub fn apply_desktop_installation_conditions(
        &mut self,
        expected: Uuid,
        command: Uuid,
        scenario: Uuid,
        changes: &Value,
        reason: &str,
    ) -> Result<MoveReceipt>
    {
        let input = json!({
            "expected_revision": expected, "command_id": command, "record_id": scenario,
            "changes": changes, "reason": reason,
        });
        let digest = canonical_hash(&json!({
            "method": "desktop.installation_conditions.apply",
            "context": {"project_id": self.id()}, "input": input,
        }))?;
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let request = PublicRequest
        {
            epoch: self.issue_epoch(now)?.id,
            key: command.to_string(),
            digest,
            command,
            expected,
            edit: PublicEdit::InstallationConditions { input },
        };
        let (receipt, _) = self.public_edit(request, now)?;
        Ok(receipt)
    }
}
