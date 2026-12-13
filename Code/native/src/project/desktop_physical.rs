//! @brief 데스크톱 물리 구성의 조회와 검토를 공개 편집과 같은 개정 기록자에 연결한다.

use super::{Project, PublicEdit, PublicRequest};
use crate::physical_setup::{self, Section, StepAdmission};
use crate::{Error, MoveReceipt, Result, canonical_hash};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

mod selection;
mod step;
mod step_import;
pub use step_import::DesktopStepReview;

/// @brief 검토와 적용이 같은 입력만 허용하도록 하고 임의 STEP 토큰은 차단한다.
fn physical_input(edit: &Value) -> Result<Value>
{
    const FIELDS: [&str; 5] = ["section", "record_id", "operation", "changes", "reason"];
    let mut input = edit.as_object().filter(|fields|
    {
        fields.len() == FIELDS.len() && FIELDS.iter().all(|key| fields.contains_key(*key))
    }).cloned().ok_or(Error::Schema("물리 구성 편집의 입력 필드가 다릅니다."))?;
    input.insert("step_token".into(), Value::Null);
    Ok(Value::Object(input))
}

impl Project
{
    /// @brief 지정한 현재 개정에서 공개 물리 구성과 같은 편집 필드 및 단면을 조회한다.
    pub fn desktop_physical_setup(
        &self,
        expected: Uuid,
        section: &str,
        record_id: Option<Uuid>,
        cad_configured: bool,
    ) -> Result<Value>
    {
        if self.head() != expected
        {
            return Err(Error::Conflict("현재 개정에서 물리 구성을 다시 조회하십시오."));
        }
        let section = Section::parse(&json!(section))?;
        let selection = section.selection(&json!(record_id))?;
        physical_setup::read(&self.read_revision(expected)?, section, selection, cad_configured)
    }

    /// @brief 기본 적층도 표면층과 같은 편집·검토 규칙으로 계산한다.
    pub fn preview_desktop_stack(
        &self,
        expected: Uuid,
        changes: &Value,
        reason: &str,
    ) -> Result<Value>
    {
        self.preview_desktop_physical_setup(expected, &json!({
            "section": "stack",
            "record_id": null,
            "operation": "set",
            "changes": changes,
            "reason": reason,
        }))
    }

    /// @brief 실제로 적용할 요청을 복사한 후 단면, 출처, 해석 제외 상태를 검토한다.
    /// @details 신규 레코드의 검토 ID는 이 응답에만 유효하며 적용할 때 전달하지 않는다.
    pub fn preview_desktop_physical_setup(&self, expected: Uuid, edit: &Value) -> Result<Value>
    {
        if self.head() != expected
        {
            return Err(Error::Conflict("현재 개정에서 물리 구성을 다시 검토하십시오."));
        }
        let document = self.read_revision(expected)?;
        if document["schema_version"] != "rfad.project/0.6"
        {
            return Err(Error::Version("현재 저장 형식의 개정에서 물리 구성을 편집할 수 있습니다."));
        }
        let input = physical_input(edit)?;
        let section = Section::parse(&input["section"])?;
        let update = physical_setup::prepare(&document, &input, StepAdmission
        {
            reviewed: None,
            worker: None,
            busy: self.has_cad_work(),
        })?;
        let selection = if input["operation"] == "remove"
        {
            None
        }
        else
        {
            update.changed_ids.first().copied()
        };
        physical_setup::read(&update.document, section, selection, false)
    }

    /// @brief STEP 교체가 필요 없는 구역 편집을 동일한 공개 검증·영수증·실행 취소 경로에 한 번 게시한다.
    /// @param expected 편집을 시작한 기준 개정이다. 재전송할 때도 같은 값을 사용한다.
    /// @param command 한 번 검토한 입력에 할당한 명령 ID이며 재전송 시 그대로 사용한다.
    /// @param edit 구역, 선택 ID, 작업, 변경 필드와 사용자 변경 사유다.
    /// @return 적용한 개정의 영수증이다. 저장 기준점은 별도의 save 호출에서 갱신한다.
    pub fn apply_desktop_physical_setup(
        &mut self,
        expected: Uuid,
        command: Uuid,
        edit: &Value,
    ) -> Result<MoveReceipt>
    {
        let input = physical_input(edit)?;
        let cad = StepAdmission
        {
            reviewed: None,
            worker: None,
            busy: self.has_cad_work(),
        };
        self.submit_desktop_physical(expected, command, input, cad)
    }

    /// @brief 기존 물체 편집과 새 STEP 등록에 같은 명령 해시·영수증·복원 경로를 사용한다.
    fn submit_desktop_physical(&mut self, expected: Uuid, command: Uuid, mut input: Value, cad: StepAdmission)
        -> Result<MoveReceipt>
    {
        input["expected_revision"] = json!(expected);
        input["command_id"] = json!(command);
        let digest = canonical_hash(&json!({
            "method": "physical.setup.apply",
            "context": {"project_id": self.id()},
            "input": input,
        }))?;
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let epoch = self.issue_epoch(now)?.id;
        let request = PublicRequest
        {
            epoch,
            key: command.to_string(),
            digest,
            command,
            expected,
            edit: PublicEdit::PhysicalSetup { input, cad },
        };
        let (receipt, _) = self.public_edit(request, now)?;
        Ok(receipt)
    }
}

#[cfg(test)]
mod tests;
