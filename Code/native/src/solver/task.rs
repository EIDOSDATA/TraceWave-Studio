//! @brief 실제 openEMS 실행을 스테이징하고 작업 기록자가 완료를 게시하게 한다.

use super::{RunControl, RunInput, SolverMode, SolverProgress, StagedSolve, reference, solver_digest};
use crate::{Error, Result, canonical_bytes};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use uuid::Uuid;

pub(crate) struct SolverInputs
{
    pub plan: Value,
    pub prepared_ref: Value,
    pub xml: Vec<Vec<u8>>,
    pub run: Uuid,
    pub timeout: f64,
}

/// @brief 같은 작업 감독에서 사용할 사용자 PCB와 고정 참조의 봉인 입력이다.
enum PlannedRun
{
    Pcb(RunInput),
    Reference(SolverInputs),
}

pub(crate) struct SolverTask
{
    handle: Option<JoinHandle<Result<StagedSolve>>>,
    cancelled: Arc<AtomicBool>,
    progress: Arc<SolverProgress>,
    requested: Option<Instant>,
}

impl SolverTask
{
    pub fn launch(root: PathBuf, mode: SolverMode, command: SolverInputs) -> Result<Self>
    {
        let expected = command.plan["runtime_identity"]["engine_sha256"].as_str()
            .ok_or(Error::Integrity("실행 계획에 네이티브 해석기 SHA-256이 없습니다."))?.to_owned();
        if let SolverMode::OpenEms(executable) = &mode
            && solver_digest(executable)? != expected
        {
            return Err(Error::Version("계획에서 고정한 openEMS 실행 파일과 다릅니다."));
        }
        let timeout = Duration::try_from_secs_f64(command.timeout)
            .map_err(|_| Error::Resource("해석 시간 예산을 읽을 수 없습니다."))?;
        let deadline = Instant::now().checked_add(timeout).ok_or(Error::Resource("해석 시간 예산이 너무 큽니다."))?;
        let plan = &command.plan;
        let input = if plan["analysis_profile"] == reference::PROFILE
        {
            PlannedRun::Reference(command)
        }
        else
        {
            let mut proof = json!({"project_id":plan["snapshot"]["project_id"],"revision_id":plan["snapshot"]["revision_id"],
                "source_hash":plan["snapshot"]["content_hash"],"analysis_plan_id":plan["plan_id"],
                "prepared_plan_id":command.prepared_ref["prepared_plan_id"],"prepared_plan_hash":command.prepared_ref["content_hash"]});
            if let Some(grid) = plan["snapshot"].get("grid_candidate")
            {
                proof["grid_candidate"] = grid.clone();
            }
            PlannedRun::Pcb(RunInput {
                case:serde_json::from_value(plan["case"]["native"].clone())?,
                projected:Some(plan["case"]["projection"].clone()),
                supplied_bytes:canonical_bytes(&plan["case"]["settings"])?,
                proof,
                xml:Some(command.xml), run:command.run,
                nf2ff_sha256:plan["runtime_identity"]["nf2ff_sha256"].as_str().map(str::to_owned),
            })
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(SolverProgress::default());
        let signal = Arc::clone(&cancelled);
        let visible = Arc::clone(&progress);
        let handle = std::thread::Builder::new().name("tracewave-openems".to_owned()).spawn(move || {
            let control = RunControl {cancelled:&signal, deadline:Some(deadline), progress:Some(&visible)};
            match input
            {
                PlannedRun::Pcb(input) => input.execute(&root, &mode, &expected, &control),
                PlannedRun::Reference(input) => reference::execute(&root, &input, &mode, &expected, &control),
            }
        })?;
        Ok(Self {handle:Some(handle), cancelled, progress, requested:None})
    }

    pub fn pid(&self) -> Option<u32>
    {
        let pid = self.progress.process_id.load(Ordering::Acquire);
        (pid != 0).then_some(pid)
    }

    pub fn request_cancel(&mut self, requested: Instant)
    {
        self.requested.get_or_insert(requested);
        self.cancelled.store(true, Ordering::Release);
    }

    pub fn termination(&self) -> Value
    {
        let pid = self.progress.terminated_id.load(Ordering::Acquire);
        let last = self.progress.process_id.load(Ordering::Acquire);
        let exited = self.progress.exited_id.load(Ordering::Acquire);
        json!({"native_process_id":(pid != 0).then_some(pid),"termination_confirmed":last == exited,
            "native_reap_ms":self.requested.map(|time| time.elapsed().as_secs_f64() * 1000.0)})
    }

    pub fn poll(&mut self) -> Option<Result<StagedSolve>>
    {
        if !self.handle.as_ref().is_some_and(|handle| handle.is_finished())
        {
            return None;
        }
        self.join()
    }

    pub fn stop(&mut self)
    {
        self.cancelled.store(true, Ordering::Release);
        self.join();
    }

    fn join(&mut self) -> Option<Result<StagedSolve>>
    {
        self.handle.take().map(|handle| {
            handle.join().unwrap_or(Err(Error::Solver("네이티브 해석 작업이 비정상 종료됐습니다.")))
        })
    }
}

impl Drop for SolverTask
{
    fn drop(&mut self)
    {
        self.stop();
    }
}
