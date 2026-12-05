//! @brief 기존 준비 자료의 체크포인트 입력과 실제 실행 자격 여부를 조회한다.

use super::{Operation, Project, solver_conditions::{recorded_settings, rows}};
use crate::{Error, Result, archive::valid_digest, canonical_bytes, physical_setup::identity, solver::NATIVE_PCB_PROFILE};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

pub(crate) const METHOD: &str = "solver.checkpoint.sources";
pub(crate) const PROFILE: &str = "rfad.checkpoint-sources/0.1";

impl Project
{
    /// @brief 준비 번호 또는 완료 결과 번호를 소유 화면의 실제 준비 계획으로 연결한다.
    pub(crate) fn checkpoint_sources(&self, input: &Value) -> Result<Value>
    {
        let fields = input.as_object().filter(|fields| fields.len() <= 1
            && fields.keys().all(|key| matches!(key.as_str(),"prepared_plan_id" | "artifact_id")))
            .ok_or(Error::Schema("체크포인트 조회에는 준비 계획이나 결과 번호 하나가 필요합니다."))?;
        let mut plans = BTreeMap::new();
        for job in self.state.jobs.values().filter(|job| job.state() == "completed" && matches!(job.operation,Operation::SolverPrepare { .. }))
        {
            let result = job.events.last().and_then(|event| event.get("operation_result"))
                .ok_or(Error::Integrity("완료한 준비 작업의 공개 응답이 없습니다."))?;
            let prepared = identity(&result["prepared_plan"]["prepared_plan_id"])?;
            if plans.insert(prepared,result).is_some()
            {
                return Err(Error::Integrity("같은 준비 계획의 완료 작업이 여러 개 있습니다."));
            }
        }
        let selected = if let Some(artifact) = fields.get("artifact_id")
        {
            let job = self.completed_solver_job(identity(artifact)?)?;
            let Operation::SolverRun {prepared_plan,..} = &job.operation else
            {
                return Err(Error::Integrity("완료 결과에 실제 준비 계획이 없습니다."));
            };
            let id = identity(&prepared_plan["prepared_plan_id"])?;
            let record = plans.get(&id).ok_or(Error::MissingArtifact("이 프로젝트의 준비 계획을 찾을 수 없습니다."))?;
            if record["prepared_plan"] != *prepared_plan
            {
                return Err(Error::Integrity("결과의 준비 계획 참조가 원래 작업과 다릅니다."));
            }
            id
        }
        else if let Some(prepared) = fields.get("prepared_plan_id")
        {
            identity(prepared)?
        }
        else
        {
            return Ok(json!({"plans":plans.keys().collect::<Vec<_>>()}));
        };
        let record = plans.get(&selected).ok_or(Error::MissingArtifact("이 프로젝트의 준비 계획을 찾을 수 없습니다."))?;
        Ok(json!({"sources":[self.checkpoint_source(selected,record)?]}))
    }

    fn checkpoint_source(&self, id: Uuid, record: &Value) -> Result<Value>
    {
        let prepared = self.read_solver_artifact(&record["prepared_plan"])?;
        let plan = self.read_solver_artifact(&prepared["analysis_plan"])?;
        if prepared["prepared_plan_id"] != json!(id) || plan["plan_id"] != prepared["analysis_plan"]["plan_id"]
            || prepared["snapshot"] != plan["snapshot"] || plan["snapshot"]["project_id"] != json!(self.id())
            || record["preparation_artifact"] != prepared["preparation_artifact"]
        {
            return Err(Error::Integrity("준비 자료의 설계 개정이나 소유 프로젝트가 다릅니다."));
        }
        let reason = eligibility(&plan);
        let mut result = json!({"prepared_plan_id":id,"project_id":self.id(),"revision_id":plan["snapshot"]["revision_id"],"reason":reason});
        if !reason.is_empty()
        {
            return Ok(result);
        }
        let report_bytes = self.read_artifact_reference(&prepared["preparation_artifact"],256 * 1024)?;
        let report: Value = serde_json::from_slice(&report_bytes)?;
        let [artifact] = rows(&report["native_input"]) else
        {
            return Err(Error::Integrity("준비 보고서에 원래 단일 포트 XML이 없습니다."));
        };
        if canonical_bytes(&report)? != report_bytes || report["analysis_plan"] != prepared["analysis_plan"]
            || report["snapshot"] != prepared["snapshot"] || report["runtime_identity"] != plan["runtime_identity"]
        {
            return Err(Error::Integrity("준비 보고서와 실제 계산 계획의 참조가 다릅니다."));
        }
        let directory = prepared["preparation_artifact"]["uri"].as_str().and_then(|uri| uri.rsplit_once('/')).map(|(parent,_)| parent)
            .ok_or(Error::Integrity("준비 보고서의 위치를 검증할 수 없습니다."))?;
        if artifact["uri"] != format!("{directory}/excitation-1.xml")
        {
            return Err(Error::Integrity("준비 보고서에 포함한 원래 입력 위치가 다릅니다."));
        }
        self.read_artifact_reference(artifact,16 * 1024 * 1024)?;
        let engine = report["runtime_identity"]["engine_sha256"].as_str().filter(|digest| valid_digest(digest))
            .ok_or(Error::Version("원래 준비에 사용한 openEMS 실행 파일을 확인할 수 없습니다."))?;
        result["xml"] = artifact.clone();
        result["engine"] = json!(engine);
        Ok(result)
    }
}

fn eligibility(plan: &Value) -> &'static str
{
    let case = &plan["case"];
    if plan["analysis_profile"] != NATIVE_PCB_PROFILE || rows(&case["native"]["ports"]).len() != 1
    {
        return "단일 급전 사용자 PCB 준비 입력이 필요합니다.";
    }
    if plan["resource_estimate"]["threads"].as_u64() != Some(1)
    {
        return "계산 예산에서 스레드 1개를 지정하고 다시 준비하십시오.";
    }
    let settings = recorded_settings(case);
    if ["field_probe","radiation","power_balance"].iter().any(|field| settings.get(*field).is_some())
        || ["field_probe","radiation"].iter().any(|field| case["native"].get(*field).is_some())
    {
        return "방사, 필드 및 전력 수지 기록을 끄고 다시 준비하십시오.";
    }
    ""
}
