//! @brief 기록자를 열지 않고 복구에 필요한 작업 상태와 종료 기록을 조회한다.

use crate::Result;
use crate::project::{Job, State, job_monitor::{active, event_pid, input_revision, title, utc}};
use time::OffsetDateTime;
use uuid::Uuid;

/// @brief 해당 입력 개정에 연결된 작업에서 마지막으로 기록한 상태다.
#[derive(Clone)]
pub struct DesktopRecoveryJob
{
    pub title: &'static str,
    pub state: String,
    pub recorded_at: Option<String>,
    pub process_id: Option<u64>,
    pub termination_confirmed: bool,
}

/// @brief 같은 상태 파일에서 읽은 두 개정의 작업과 미종료 작업 개수를 보관한다.
#[derive(Clone)]
pub struct DesktopRecoveryWork
{
    pub observed_at: String,
    pub saved_job: Option<DesktopRecoveryJob>,
    pub candidate_job: Option<DesktopRecoveryJob>,
    pub unfinished_jobs: usize,
    pub unfinished_studies: usize,
    pub unfinished_sweeps: usize,
}

impl DesktopRecoveryWork
{
    pub(super) fn read(raw: &[u8]) -> Result<Self>
    {
        let state: State = serde_json::from_slice(raw)?;
        let [unfinished_jobs, unfinished_studies, unfinished_sweeps] = unfinished_work(&state);
        Ok(Self {
            observed_at: utc(OffsetDateTime::now_utc().unix_timestamp()),
            saved_job: latest_job(&state, state.saved),
            candidate_job: (state.head != state.saved).then(|| latest_job(&state, state.head)).flatten(),
            unfinished_jobs,
            unfinished_studies,
            unfinished_sweeps,
        })
    }

    /// @brief 프로젝트 전체에서 복구 전에 종료 상태를 다시 확인할 기록이 있는지 반환한다.
    pub fn has_unfinished_work(&self) -> bool
    {
        self.unfinished_jobs != 0 || self.unfinished_studies != 0 || self.unfinished_sweeps != 0
    }
}

/// @brief 작업 및 상위 연구가 기록한 상태로 복구 대상의 미종료 항목을 센다.
pub(super) fn unfinished_work(state: &State) -> [usize; 3]
{
    [
        state.jobs.values().filter(|job| active(job)).count(),
        state.studies.values().filter(|study| study.state.active()).count(),
        state.design_sweeps.values().filter(|sweep| sweep.has_active_work()).count(),
    ]
}

fn latest_job(state: &State, revision: Uuid) -> Option<DesktopRecoveryJob>
{
    let job = state.jobs.values().filter(|job| input_revision(job) == Some(revision)).max_by_key(|job|
        (active(job), recorded_time(job), job.operation.uses_native_worker(), job.accepted_at, job.id))?;
    let last = job.events.last()?;
    Some(DesktopRecoveryJob {
        title: title(&job.operation),
        state: job.state().to_owned(),
        recorded_at: recorded_time(job).map(utc),
        process_id: job.events.iter().rev().find_map(event_pid),
        termination_confirmed: last["termination_confirmed"].as_bool().unwrap_or(false),
    })
}

fn recorded_time(job: &Job) -> Option<i64>
{
    job.events.last()?.get("timestamp")?.as_i64()
}
