//! @brief 저장된 설치 조건·기본 환경을 복제하지 않고 비활성 후보 한 건만 검토한다.

use super::model::Baseline;
use serde_json::{Value, json};
use tracewave_core::{Error, MoveReceipt, Project, Result};
use uuid::Uuid;

/// @brief 미리보기의 임시 ID와 실제 적용 영수증의 ID를 서로 바꾸지 않는다.
pub(super) struct Checked
{
    revision: Uuid,
    command: Uuid,
    input: Value,
    pub(super) source: String,
}

impl Checked
{
    /// @brief 기본값 채우기나 활성 전환 없이 새 행의 이름과 실제 출처만 대조한다.
    pub(super) fn preview(base: &Baseline, project: &Project, name: &str, reason: &str) -> Result<Self>
    {
        if name.trim().is_empty()
        {
            return Err(Error::Schema("새 설치 시나리오의 이름을 입력하십시오."));
        }
        if name.chars().count() > 128
        {
            return Err(Error::Schema("새 설치 시나리오 이름을 128자 이내로 줄이십시오."));
        }
        if reason.trim().is_empty()
        {
            return Err(Error::Schema("새 설치 시나리오의 추가 사유를 입력하십시오."));
        }
        if reason.chars().count() > 512
        {
            return Err(Error::Schema("설치 시나리오 추가 사유를 512자 이내로 줄이십시오."));
        }
        let input = json!({
            "section": "scenario",
            "record_id": null,
            "operation": "set",
            "changes": {"name": name},
            "reason": reason,
        });
        let report = project.preview_desktop_physical_setup(base.revision, &input)?;
        let provisional = serde_json::from_value::<Uuid>(report["record_id"].clone())?;
        let choices = report["records"]["scenario"].as_array()
            .ok_or(Error::Schema("검토한 설치 시나리오 목록을 찾을 수 없습니다."))?;
        let known = base.choices.iter().filter(|row| row.id.is_some());
        let unchanged = known.clone().all(|row| choices.iter().any(|value|
        {
            value["id"] == json!(row.id) && value["name"] == row.name
        }));
        if report["exists"] != true || report["active_scenario_id"] != json!(base.active)
            || choices.len() != known.count() + 1 || !unchanged
            || base.choices.iter().any(|row| row.id == Some(provisional))
            || !choices.iter().any(|row| row["id"] == json!(provisional) && row["name"] == name)
        {
            return Err(Error::Conflict("새 시나리오의 이름 또는 기존 환경이 검토 결과와 다릅니다."));
        }
        let source = report["source_refs"][0].as_str()
            .ok_or(Error::Schema("새 시나리오의 출처 기록이 없습니다."))?.to_owned();
        Ok(Self
        {
            revision: base.revision,
            command: Uuid::new_v4(),
            input,
            source,
        })
    }

    /// @brief 적용된 개정에서 영수증의 단일 ID, 검토한 출처와 활성 환경을 다시 확인한다.
    pub(super) fn registered(&self, project: &Project, receipt: &MoveReceipt, active: Option<Uuid>) -> Result<Uuid>
    {
        let [id] = receipt.changed_ids.as_slice() else
        {
            return Err(Error::Integrity("새 시나리오의 등록 ID를 확인할 수 없습니다."));
        };
        let report = project.desktop_physical_setup(receipt.new_revision, "scenario", Some(*id), false)?;
        if report["record_id"] != json!(id) || report["active_scenario_id"] != json!(active)
            || report["source_refs"] != json!([self.source])
            || !report["fields"].as_array().is_some_and(|fields| fields.iter().any(|field|
            {
                field["key"] == "name" && field["value"] == self.input["changes"]["name"]
            }))
        {
            return Err(Error::Integrity("등록한 시나리오와 검토한 이름, 출처 또는 활성 환경이 다릅니다."));
        }
        Ok(*id)
    }

    /// @brief 동일한 개정과 검토 명령을 재사용한다. 검토 이후 수정한 값은 다시 확인한다.
    pub(super) fn apply(&self, project: &mut Project, name: &str, reason: &str) -> Result<MoveReceipt>
    {
        if self.input["changes"]["name"] != name || self.input["reason"] != reason
        {
            return Err(Error::Conflict("이름 또는 추가 사유가 바뀌었습니다. 다시 검토하십시오."));
        }
        project.apply_desktop_physical_setup(self.revision, self.command, &self.input)
    }
}
