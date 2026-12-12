//! @brief 데스크톱 해석의 입력 준비와 네이티브 실행을 공용 작업 이력에 기록한다.

use super::{JobRequest, Operation, Project, solver_conditions::{records, rows}, solver_jobs::public_pcb_plan};
use crate::{Error, Result, canonical_hash, native_openems, physical_setup};
use serde_json::{Value, json};
use std::path::PathBuf;
use time::OffsetDateTime;
use uuid::Uuid;

#[cfg(test)]
mod tests;

struct Preparation
{
    project: Uuid,
    root: PathBuf,
    revision: Uuid,
    condition: Uuid,
    name: String,
    command: Uuid,
    snapshot_job: Uuid,
    snapshot: Value,
    executable: PathBuf,
    profile: &'static str,
}

pub struct DesktopSolverPreparation
{
    preparation: Preparation,
    source: Value,
    settings: Value,
}

pub struct DesktopSolverPlan
{
    preparation: Preparation,
    plan: Value,
}

impl DesktopSolverPreparation
{
    /// @brief 저장 프로젝트의 쓰기 권한 없이 같은 네이티브 PCB 계획을 계산한다.
    pub fn compute(self) -> Result<DesktopSolverPlan>
    {
        let Self { preparation, source, settings } = self;
        let plan = public_pcb_plan(preparation.snapshot.clone(), source, settings, &preparation.executable)?;
        Ok(DesktopSolverPlan { preparation, plan })
    }
}

impl Project
{
    /// @brief 선택한 저장 조건의 스냅샷을 실제 작업으로 봉인하고 배경 계획 입력을 반환한다.
    pub fn begin_desktop_solver_preparation(&mut self, revision: Uuid, condition: Uuid, command: Uuid)
        -> Result<DesktopSolverPreparation>
    {
        if revision != self.saved_revision() || revision != self.head()
        {
            return Err(Error::Conflict("프로젝트를 저장한 뒤 현재 해석 조건을 선택하십시오."));
        }
        let executable = native_openems().ok_or(Error::Unsupported("openEMS 실행 환경의 연결을 확인하세요."))?;
        let document = self.read_revision(revision)?;
        let record = records(&document).iter().find(|row| row["id"] == json!(condition))
            .ok_or(Error::MissingArtifact("준비할 저장 해석 조건이 없습니다."))?;
        let name = record["name"].as_str().ok_or(Error::Integrity("저장 해석 조건 이름이 없습니다."))?.to_owned();
        let settings = record["settings"].clone();
        let profile = match rows(&document["ports"]).len()
        {
            0 => return Err(Error::Schema("해석 준비에 저장한 급전이 필요합니다.")),
            1 => "rfad.openems.pcb-single-port/0.1",
            _ => "rfad.openems.pcb-multiport/0.1",
        };
        let description = format!("실행 전 확인 · {name}");
        let input = json!({"expected_revision":revision,"description":description});
        let snapshot_id = Uuid::new_v5(&command, b"desktop.solver.snapshot");
        let (snapshot_job, snapshot) = self.run_preparation_job(command, "snapshot.create", &input, revision,
            Operation::Snapshot { description, snapshot_id })?;
        let source = self.frozen_source(&snapshot)?;
        let preparation = Preparation { project:self.id(), root:self.root.clone(), revision, condition, name, command,
            snapshot_job, snapshot, executable, profile };
        Ok(DesktopSolverPreparation { preparation, source, settings })
    }

    /// @brief 같은 사본에서 분석 계획과 네이티브 입력만 게시하고 실제 해석은 접수하지 않는다.
    pub fn publish_desktop_solver_preparation(&mut self, pending: DesktopSolverPlan) -> Result<Value>
    {
        let DesktopSolverPlan { preparation, plan } = pending;
        if self.id() != preparation.project || self.root != preparation.root
        {
            return Err(Error::Conflict("해석 준비를 시작한 프로젝트 사본이 바뀌었습니다."));
        }
        if preparation.revision != self.saved_revision() || preparation.revision != self.head()
        {
            return Err(Error::Conflict("해석 준비 중 설계가 바뀌었습니다. 현재 저장 개정으로 다시 준비하십시오."));
        }
        let snapshot = &preparation.snapshot;
        let plan_input = json!({"snapshot":{"snapshot_id":snapshot["snapshot_id"],"content_hash":snapshot["content_hash"]},
            "analysis_profile":preparation.profile,"runtime_profile":"auto","settings":plan["case"]["public_settings"]});
        let budget = plan["resource_estimate"]["max_wall_time_seconds"].as_f64()
            .ok_or(Error::Integrity("계획의 준비 시간 상한이 없습니다."))?;
        let grid = crate::solver::sealed_pcb_grid(&plan)?;
        let (plan_job, result) = self.run_preparation_job(preparation.command, "solver.plan", &plan_input, preparation.revision,
            Operation::SolverPlan { plan })?;
        let analysis = &result["analysis_plan"];
        let plan_id = physical_setup::identity(&analysis["plan_id"])?;
        let hash = analysis["content_hash"].as_str().ok_or(Error::Integrity("분석 계획의 내용 해시가 없습니다."))?;
        let input = json!({"analysis_plan":{"plan_id":plan_id,"content_hash":hash},"budget":{"timeout_seconds":budget}});
        let operation = self.solver_prepare(plan_id, hash, budget, &preparation.executable)?;
        let (prepare_job, ready) = self.run_preparation_job(preparation.command, "solver.prepare", &input, preparation.revision, operation)?;
        let report = self.read_pcb_preparation_report(&ready["preparation_artifact"], analysis, snapshot)?;
        let xml = &report["native_input"];
        Ok(json!({"revision_id":preparation.revision,"condition_id":preparation.condition,"condition_name":preparation.name,
            "command_id":preparation.command,"budget_seconds":budget,
            "excitation_wall_limit_seconds":crate::solver::PCB_EXCITATION_LIMIT_SECONDS,
            "snapshot":snapshot,"snapshot_job":preparation.snapshot_job,"plan_job":plan_job,"prepare_job":prepare_job,
            "analysis_plan":analysis,"prepared_plan":ready["prepared_plan"],"preparation_artifact":ready["preparation_artifact"],
            "mesh_statistics":ready["mesh_statistics"],"sealed_grid":grid,"native_input":xml}))
    }

    /// @brief 선택한 개정의 봉인 준비를 실제 openEMS 작업으로 한 번 접수한다.
    pub fn start_desktop_solver_run(&mut self, revision: Uuid, prepared: Uuid, hash: &str, budget: f64, command: Uuid)
        -> Result<Uuid>
    {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let input = json!({"expected_revision":revision,
            "task_plan":{"kind":"em_analysis","execution_mode":"solve_and_postprocess",
                "prepared_plan":{"prepared_plan_id":prepared,"content_hash":hash}},
            "budget":{"timeout_seconds":budget}});
        let digest = canonical_hash(&json!({"method":"job.submit","context":{"project_id":self.id()},"input":input}))?;
        let epoch = self.issue_epoch(now)?.id;
        let key = format!("gpui-solver-run-{command}");
        if let Some(receipt) = self.replay_job(epoch, &key, &digest, now)?
        {
            return physical_setup::identity(&receipt["job_id"]);
        }
        if revision != self.saved_revision() || revision != self.head()
        {
            return Err(Error::Conflict("현재 저장 개정으로 해석 입력을 다시 준비하십시오."));
        }
        let executable = native_openems();
        let operation = self.solver_submission(prepared, hash, budget, executable.as_deref(), None)?;
        if let Operation::SolverRun { prepared_plan, .. } = &operation
        {
            let sealed = self.read_solver_artifact(prepared_plan)?;
            if sealed["snapshot"]["revision_id"] != json!(revision)
            {
                return Err(Error::Conflict("봉인한 해석 입력이 현재 저장 개정과 다릅니다."));
            }
        }
        let receipt = self.admit_job(JobRequest { epoch, key, digest, expected:Some(revision), operation }, now)?;
        physical_setup::identity(&receipt["job_id"])
    }

    /// @brief 지정 작업의 네이티브 작업자를 진행시키고 공용 작업의 영속 상태를 반환한다.
    pub fn tick_desktop_solver_run(&mut self, job: Uuid) -> Result<Value>
    {
        if self.desktop_active_solver_run() == Some(job)
        {
            let executable = native_openems();
            self.tick_solver(executable.as_deref(), OffsetDateTime::now_utc().unix_timestamp())?;
        }
        self.job_status(job, 0)
    }

    /// @brief 본창을 닫기 전에 실행 중인 openEMS와 OCCT 작업자를 회수하고 종료 이벤트를 저장한다.
    pub fn stop_desktop_solver(&mut self) -> Result<()>
    {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let solver = self.stop_solver(now);
        let cad = self.stop_cad(now);
        solver?;
        cad?;
        self.park_studies(now)
    }

    fn run_preparation_job(&mut self, command: Uuid, method: &str, input: &Value, revision: Uuid,
        operation: Operation) -> Result<(Uuid, Value)>
    {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let digest = canonical_hash(&json!({"method":method,"context":{"project_id":self.id()},"input":input}))?;
        let epoch = self.issue_epoch(now)?.id;
        let key = format!("gpui-solver-{command}-{method}");
        let expected = matches!(operation, Operation::Snapshot { .. }).then_some(revision);
        let receipt = self.admit_job_with_state(JobRequest { epoch, key, digest, expected, operation }, now, |_, job| {
            job.revision = Some(revision);
        })?;
        let id = physical_setup::identity(&receipt["job_id"])?;
        self.run_pending_matching(now, |job| job.id == id)?;
        let status = self.job_status(id, 0)?;
        let last = rows(&status["events"]).last().ok_or(Error::Integrity("준비 작업 이벤트가 없습니다."))?;
        if status["state"] != "completed"
        {
            return Err(Error::Diagnostic { code:"E_CONFLICT", message:"해석 준비 작업을 완료하지 못했습니다.",
                details:json!({"job_id":id,"method":method,"reason":last["error"]["message_ko"]}) });
        }
        Ok((id, last["operation_result"].clone()))
    }
}
