//! @brief 선택한 STEP을 OCCT로 검토한 뒤 기존 물체를 보존하고 새 물체로만 등록한다.

use super::step::inspect_source;
use super::{Error, MoveReceipt, Project, Result, StepAdmission, Uuid, Value, json};
use crate::cadrun::{cad_worker_digest, selected_step};
use crate::physical_setup::ReviewedStep;
use std::path::{Path, PathBuf, absolute};

/// @brief 한 프로젝트의 한 개정에서 검토한 외부 STEP의 등록 근거다.
/// @details UI에는 보고서만 빌려 준다. 검토를 취소하면 이 값을 버리며 경로는 개정에 쓰지 않는다.
pub struct DesktopStepReview
{
    root: PathBuf,
    project: Uuid,
    revision: Uuid,
    command: Uuid,
    file: PathBuf,
    worker: PathBuf,
    source: Value,
    report: Value,
}

impl DesktopStepReview
{
    /// @brief 파일 이름·단위·고체 수와 원본 및 작업자의 SHA-256을 반환한다.
    pub fn report(&self) -> &Value
    {
        &self.report
    }

    /// @brief 최초 등록 직전에 원본과 작업자를 다시 대조하고 검토 당시의 사본만 전달한다.
    fn verified_source(&self, worker: &Path) -> Result<ReviewedStep>
    {
        if absolute(worker)? != self.worker || self.report["worker_sha256"] != cad_worker_digest(worker)?
        {
            return Err(Error::Integrity("OCCT 작업자가 바뀌었습니다. STEP 원본을 다시 검토하십시오."));
        }
        if selected_step(&self.file)?.0 != self.source
        {
            return Err(Error::Integrity("선택한 STEP 원본이 바뀌었습니다. 파일을 다시 검토하십시오."));
        }
        Ok(ReviewedStep
        {
            source: self.source.clone(),
            inspection: self.report.clone(),
        })
    }
}

impl Project
{
    /// @brief 원본을 선택한 시점의 개정과 바이트를 고정한 뒤 별도 스레드에서 실행할 검토를 만든다.
    /// @details 반환한 작업과 검토 결과는 프로젝트의 쓰기 잠금이나 편집 권한을 갖지 않는다.
    pub fn prepare_desktop_step_import(&self, expected: Uuid, file: &Path, worker: &Path)
        -> Result<impl FnOnce() -> Result<DesktopStepReview> + Send + 'static + use<>>
    {
        self.check_desktop_step(expected)?;
        let root = self.root.clone();
        let project = self.id();
        let file = absolute(file)?;
        let worker = absolute(worker)?;
        let (source, bytes) = selected_step(&file)?;
        Ok(move ||
        {
            let mut report = inspect_source(&worker, &source, &bytes, expected)?;
            report["project_id"] = json!(project);
            report["bytes"] = json!(bytes.len());
            Ok(DesktopStepReview
            {
                root,
                project,
                revision: expected,
                command: Uuid::new_v4(),
                file,
                worker,
                source,
                report,
            })
        })
    }

    /// @brief 선택한 시나리오의 원점에 표시 전용 STEP 물체를 추가하고 저장 전 개정의 영수증을 발급한다.
    /// @details 같은 검토와 입력을 재전송하면 원본 파일 없이도 기존 영수증만 반환한다.
    /// 개정이 바뀌면 검토 근거를 넘기지 않아 새 등록을 금지한다.
    pub fn apply_desktop_step_import(&mut self, review: &DesktopStepReview, worker: &Path,
        scenario: Uuid, name: &str, reason: &str) -> Result<MoveReceipt>
    {
        if self.root != review.root || self.id() != review.project
        {
            return Err(Error::Conflict("STEP을 검토한 프로젝트에서 등록하십시오."));
        }
        let reviewed = if self.head() == review.revision
        {
            self.check_desktop_step(review.revision)?;
            Some(review.verified_source(worker)?)
        }
        else
        {
            None
        };
        let cad = StepAdmission
        {
            reviewed,
            worker: Some(review.worker.clone()),
            busy: self.has_cad_work(),
        };
        let input = json!({
            "section": "part", "record_id": null, "operation": "set",
            "step_token": review.command, "reason": reason,
            "changes": {
                "kind": "step", "scenario_id": scenario, "name": name,
                "x": "0", "y": "0", "z": "0", "yaw": "0",
                "visible": true, "include_in_export": false, "include_in_em": false,
            },
        });
        self.submit_desktop_physical(review.revision, review.command, input, cad)
    }
}
