//! @brief 공개 외부 STEP 원본 미리보기와 개정에 고정한 검토 토큰이다.

use super::{Authority, Error, Project, Session, Uuid, VERSION, Value, fields, identity, json};
use crate::Result;
use crate::cadrun::{cad_worker_digest, inspect_step, prepare_step, saved_step_bytes};
use std::collections::VecDeque;

const SETUP_KEY: &str = "rfad.physical_setup";
const MAX_PREVIEWS: usize = 16;

struct StepProof
{
    project: Uuid,
    revision: Uuid,
    source: Value,
    inspection: Value,
    worker_hash: String,
}

#[derive(Default)]
pub(super) struct StepPreviews(VecDeque<(Uuid, StepProof)>);

impl Session
{
    /// @brief 현재 개정에서 새 외부 STEP을 검토하거나 저장된 바이트를 다시 읽는다.
    pub(super) fn physical_step_preview(&mut self, params: &Value) -> Result<Value>
    {
        let context = &params["context"];
        let input = &params["input"];
        if !fields(params, &["contract_version", "context", "input"])
            || !fields(context, &["project_id"]) || identity(&context["project_id"])? != self.project().id()
        {
            return Err(Error::Schema("외부 STEP 조회에는 연 프로젝트 ID가 필요합니다."));
        }
        if params["contract_version"] != VERSION
        {
            return Err(Error::Version("지원하지 않는 공개 API 버전입니다."));
        }
        let saved = fields(input, &["expected_revision", "record_id"]);
        if !saved && !fields(input, &["expected_revision", "name", "chunks"])
        {
            return Err(Error::Schema("STEP 원본의 이름과 청크 또는 저장된 외부 물체 ID가 필요합니다."));
        }
        let project = self.project().id();
        let revision = identity(&input["expected_revision"])?;
        if revision != self.project().head()
        {
            return Err(Error::Conflict("현재 개정에서 외부 STEP을 다시 조회하십시오."));
        }
        let (source, bytes) = if saved
        {
            let id = identity(&input["record_id"])?;
            let document = self.project().read_revision(revision)?;
            let record = document["extensions"][SETUP_KEY]["parts"].as_array().into_iter().flatten()
                .find(|row| row["id"] == json!(id)).ok_or(Error::Conflict("현재 개정에서 저장된 외부 물체를 찾을 수 없습니다."))?;
            if record["kind"] != "step" || record["step"].is_null()
            {
                return Err(Error::Schema("저장된 외부 STEP 원본이 없습니다."));
            }
            (record["step"].clone(), saved_step_bytes(&record["step"])?)
        }
        else
        {
            prepare_step(&input["name"], &input["chunks"])?
        };
        let worker = self.cad_worker.as_deref().ok_or(Error::Unsupported("외부 STEP을 읽을 OCCT 작업자가 필요합니다."))?;
        let worker_hash = cad_worker_digest(worker)?;
        if saved
        {
            if let Some((_, proof)) = self.step_previews.0.iter().rev().find(|(_, proof)| {
                proof.project == project && proof.revision == revision && proof.worker_hash == worker_hash
                    && proof.source["sha256"] == source["sha256"]
            })
            {
                return Ok(preview_response(&proof.inspection, &source, None));
            }
        }
        if self.project().has_cad_work()
            || matches!(&self.authority, Authority::Workspace {background, ..} if background.values().any(Project::has_cad_work))
        {
            return Err(Error::Resource("다른 CAD 작업이 끝난 뒤 외부 STEP을 미리 보십시오."));
        }
        let inspection = inspect_step(worker, &bytes, &worker_hash)?;
        let token = (!saved).then(Uuid::new_v4);
        let response = preview_response(&inspection, &source, token);
        if let Some(token) = token
        {
            if self.step_previews.0.len() >= MAX_PREVIEWS
            {
                self.step_previews.0.pop_front();
            }
            self.step_previews.0.push_back((token, StepProof {project, revision, source, inspection, worker_hash}));
        }
        Ok(response)
    }
}

fn preview_response(inspection: &Value, source: &Value, token: Option<Uuid>) -> Value
{
    let mut response = inspection.clone();
    response["preview_token"] = json!(token);
    response["name"] = source["name"].clone();
    response
}
