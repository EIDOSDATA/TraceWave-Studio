//! @brief 검증 단계의 선행 조건과 누적 예약을 기존 해석 작업과 함께 영속화한다.

use super::*;
use crate::solver::{make_reference_plan, native_runtime_identity};
use definition::{AUXILIARY_SECONDS, CPU_SECONDS, LIMIT, WALL_SECONDS};

#[derive(Clone, Copy, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Phase
{
    Plan,
    Prepare,
    Solve,
    Postprocess,
}

impl Phase
{
    const ALL: [Self; 4] = [Self::Plan, Self::Prepare, Self::Solve, Self::Postprocess];

    fn name(self) -> &'static str
    {
        match self
        {
            Self::Plan => "plan",
            Self::Prepare => "prepare",
            Self::Solve => "solve",
            Self::Postprocess => "postprocess",
        }
    }

    fn completed(self) -> &'static str
    {
        match self
        {
            Self::Plan => "planned",
            Self::Prepare => "prepared",
            Self::Solve => "solved",
            Self::Postprocess => "postprocessed",
        }
    }

    fn previous(self) -> Option<Self>
    {
        match self
        {
            Self::Plan => None,
            Self::Prepare => Some(Self::Plan),
            Self::Solve => Some(Self::Prepare),
            Self::Postprocess => Some(Self::Solve),
        }
    }

    fn timeout(self) -> u64
    {
        match self
        {
            Self::Plan => 0,
            Self::Prepare | Self::Postprocess => AUXILIARY_SECONDS,
            Self::Solve => CPU_SECONDS,
        }
    }
}

impl Project
{
    /// @brief 접수한 단계와 영구 예산 사용량을 기존 작업 접수와 한 기록으로 게시한다.
    pub(super) fn advance_rf_validation(&mut self, request: RfValidationRequest<'_>, engine: Option<&Path>,
        other_slot_busy: bool, now: i64) -> Result<Value>
    {
        let input = request.input;
        if !closed(input, &["validation_id", "case_id", "phase"])
        {
            return Err(Error::Schema("명시한 검증 사례와 실행 단계가 필요합니다."));
        }
        let case_id = input["case_id"].as_str().filter(|id| id.chars().count() <= 32)
            .ok_or(Error::Schema("명시한 검증 사례와 실행 단계를 지원하지 않습니다."))?;
        let phase = serde_json::from_value::<Phase>(input["phase"].clone())
            .map_err(|_| Error::Schema("명시한 검증 사례와 실행 단계를 지원하지 않습니다."))?;
        self.check_epoch(request.epoch, now)?;
        let mut record = self.rf_validation_record(&input["validation_id"])?.clone();
        let plan = verified_json(self, &record.definition)?;
        if record.cancelled
        {
            return Err(Error::Conflict("취소한 캠페인은 자동 재개하지 않습니다."));
        }
        let runtime_changed = || Error::Version("검토 시 고정한 실행 환경이 없거나 바뀌었습니다.");
        let engine = engine.ok_or_else(runtime_changed)?;
        let runtime = native_runtime_identity(engine, true).map_err(|_| runtime_changed())?;
        if plan["runtime_identity"] != runtime
        {
            return Err(runtime_changed());
        }
        let cases = plan["cases"].as_array().ok_or(Error::Integrity("고정 캠페인의 사례 목록이 필요합니다."))?;
        let case = cases.iter().find(|case| case["case_id"] == case_id)
            .ok_or(Error::Schema("고정 캠페인에 없는 사례입니다."))?;
        if !case["blocked_reason"].is_null()
        {
            return Err(match case["group"].as_str()
            {
                Some("sheet") => Error::Unsupported("실행 전에 차단된 사례입니다: native_excitation_and_boundary_contract_unresolved"),
                _ => Error::Unsupported("실행 전에 차단된 사례입니다: finite_feed_cross_section_and_terminal_contract_unresolved"),
            });
        }
        if record.jobs.get(case_id).is_some_and(|jobs| jobs.contains_key(&phase))
        {
            return Err(Error::Conflict("이미 접수한 검증 단계를 다시 실행할 수 없습니다."));
        }
        if let Some(before) = phase.previous()
        {
            record.completed(self, case_id, before)?;
        }
        if phase == Phase::Solve
        {
            for sibling in cases.iter().filter(|sibling| sibling["group"] == case["group"] && sibling["blocked_reason"].is_null())
            {
                let sibling = sibling["case_id"].as_str().ok_or(Error::Integrity("고정 PEC 사례 ID가 필요합니다."))?;
                record.completed(self, sibling, Phase::Prepare)?;
            }
        }
        if phase != Phase::Plan && (other_slot_busy || self.has_solver_work() || self.has_study_work() || self.has_design_sweep_work())
        {
            return Err(Error::Resource("작업 영역의 openEMS 슬롯을 다른 작업이 사용 중입니다."));
        }
        let timeout = phase.timeout();
        let reserved = if phase == Phase::Plan { 0 } else { timeout + 60 };
        let started = *record.started_at.get_or_insert(now);
        if elapsed(started, now).saturating_add(reserved) > WALL_SECONDS
        {
            return Err(Error::Resource("중단 시간을 포함한 캠페인 벽시계 예산이 부족합니다."));
        }
        let usage = &mut record.usage;
        usage.native_solves += u64::from(phase == Phase::Solve);
        usage.worker_calls += u64::from(phase != Phase::Plan);
        usage.analysis_seconds += if phase == Phase::Solve { timeout } else { 0 };
        usage.worker_reserved_seconds += reserved;
        usage.disk_bytes += if phase == Phase::Plan { 8 * 1024 * 1024 } else { 672 * 1024 * 1024 };
        if usage.native_solves > LIMIT.native_solves || usage.worker_calls > LIMIT.worker_calls
            || usage.analysis_seconds > LIMIT.analysis_seconds || usage.worker_reserved_seconds > LIMIT.worker_reserved_seconds
            || usage.disk_bytes > LIMIT.disk_bytes
        {
            return Err(Error::Resource("RF 캠페인의 누적 검증 예산이 부족합니다."));
        }
        let operation = match phase
        {
            Phase::Plan =>
            {
                let source = self.frozen_source(&record.snapshot)?;
                let analysis = make_reference_plan(record.snapshot.clone(), source, case["settings"].clone(), engine)?;
                if canonical_hash(&analysis["case"])? != case["fixture_hash"] || analysis["runtime_identity"] != plan["runtime_identity"]
                {
                    return Err(Error::Integrity("검증 캠페인이 고정한 물리 사례 또는 실행 환경이 다릅니다."));
                }
                Operation::SolverPlan {plan: analysis}
            }
            Phase::Prepare =>
            {
                let previous = &record.completed(self, case_id, Phase::Plan)?["analysis_plan"];
                let plan_id = identity(&previous["plan_id"])?;
                let hash = previous["content_hash"].as_str().ok_or(Error::Integrity("등록한 고정 분석 계획의 해시가 필요합니다."))?;
                self.solver_prepare(plan_id, hash, timeout as f64, engine)?
            }
            Phase::Solve | Phase::Postprocess =>
            {
                let previous = &record.completed(self, case_id, Phase::Prepare)?["prepared_plan"];
                let id = identity(&previous["prepared_plan_id"])?;
                let hash = previous["content_hash"].as_str().ok_or(Error::Integrity("등록한 고정 준비 계획의 해시가 필요합니다."))?;
                let raw = if phase == Phase::Postprocess
                {
                    Some(identity(&record.completed(self, case_id, Phase::Solve)?["artifact_id"])?)
                }
                else
                {
                    None
                };
                self.solver_submission(id, hash, timeout as f64, Some(engine), raw)?
            }
        };
        let external = external_key(request.epoch, request.key)?;
        record.jobs.entry(case_id.to_owned()).or_default().insert(phase, external);
        let job = JobRequest {epoch: request.epoch, key: request.key.to_owned(), digest: request.digest, expected: None, operation};
        self.admit_job_with_state(job, now, move |state, job|
        {
            if phase != Phase::Plan
            {
                job.output_limit_bytes = Some(128 * 1024 * 1024);
            }
            state.rf_validations.insert(record.id, record);
        })
    }

    /// @brief 캠페인의 모든 활동을 정지 요청하고 네이티브 종료 확인 전까지 요청 상태를 유지한다.
    pub(super) fn cancel_rf_campaign(&self, state: &mut State, id: Uuid, now: i64) -> Result<Value>
    {
        let record = state.rf_validations.get_mut(&id).ok_or(Error::Integrity("취소할 검증 캠페인이 필요합니다."))?;
        let mut running = false;
        let reason = "RF 검증 캠페인의 명시적 취소";
        for key in record.jobs.values().flat_map(BTreeMap::values)
        {
            let job = state.jobs.get_mut(key).ok_or(Error::Integrity("취소할 검증 단계의 소유 작업이 없습니다."))?;
            if job.operation.uses_native_worker() && matches!(job.state(), "preparing" | "running" | "postprocessing")
            {
                job.add_event("cancel_requested", now, Some(("reason", json!(reason))));
            }
            else
            {
                job.cancel_queued(reason, now);
            }
            running |= !terminal(job.state());
        }
        record.cancelled = true;
        let status = if running { "cancel_requested" } else { "cancelled" };
        Ok(json!({"validation_id": id, "status": status}))
    }
}

impl Campaign
{
    /// @brief 완료한 선행 작업의 봉인 응답만 다음 단계에서 사용한다.
    fn completed<'a>(&self, project: &'a Project, case: &str, phase: Phase) -> Result<&'a Value>
    {
        let key = self.jobs.get(case).and_then(|jobs| jobs.get(&phase));
        let job = key.and_then(|key| project.state.jobs.get(key));
        job.filter(|job| job.state() == "completed").and_then(|job| job.events.last())
            .and_then(|event| event.get("operation_result"))
            .ok_or(Error::Conflict("선행 단계의 성공과 실행 종료를 먼저 확인해야 합니다."))
    }

    /// @brief 예약이 남은 작업과 종료한 캠페인의 상태를 조회에 맞게 계산한다.
    pub(super) fn lifecycle(&self, project: &Project) -> Result<(&'static str, bool)>
    {
        let mut active = false;
        for key in self.jobs.values().flat_map(BTreeMap::values)
        {
            let job = project.state.jobs.get(key).ok_or(Error::Integrity("검증 단계의 소유 작업이 없습니다."))?;
            active |= !terminal(job.state());
        }
        let state = match (self.cancelled, active)
        {
            (true, true) => "cancel_requested",
            (true, false) => "cancelled",
            (false, true) => "running",
            (false, false) => "plan",
        };
        Ok((state, active))
    }

    /// @brief 과거 보고서를 섞지 않은 현재 작업과 예산, 명시한 비교 조건을 조회한다.
    pub(super) fn current_view(&self, project: &Project, now: i64) -> Result<Value>
    {
        let plan = verified_json(project, &self.definition)?;
        let mut cases = Vec::new();
        for case in plan["cases"].as_array().ok_or(Error::Integrity("검증의 고정 사례 목록이 필요합니다."))?
        {
            let id = case["case_id"].as_str().ok_or(Error::Integrity("검증 사례 ID가 없습니다."))?;
            let mut states = serde_json::Map::new();
            let mut execution_state = "not_started".to_owned();
            for phase in Phase::ALL
            {
                if let Some(job) = self.jobs.get(id).and_then(|phases| phases.get(&phase))
                {
                    let job = project.state.jobs.get(job).ok_or(Error::Integrity("검증 단계의 소유 작업이 없습니다."))?;
                    let event = job.events.last().ok_or(Error::Integrity("검증 단계의 작업 상태 기록이 없습니다."))?;
                    execution_state = if job.state() == "completed" { phase.completed() } else { job.state() }.to_owned();
                    states.insert(phase.name().to_owned(), json!({"job_id": job.id, "state": job.state(),
                        "resource_reserved": phase != Phase::Plan && !terminal(job.state()),
                        "operation_result": event["operation_result"], "error": event["error"]}));
                }
            }
            if !case["blocked_reason"].is_null()
            {
                execution_state = "blocked_before_execution".to_owned();
            }
            cases.push(json!({"case_id": id, "name": case["name"], "group": case["group"], "axis": case["axis"],
                "level": case["level"], "grid_mm": case["grid_mm"], "blocked_reason": case["blocked_reason"],
                "phase_states": states, "execution_state": execution_state, "source": null, "pin": null}));
        }
        let mut usage = serde_json::to_value(self.usage)?;
        usage["wall_seconds"] = json!(self.started_at.map_or(0, |started| elapsed(started, now)));
        let axes = ["mesh", "boundary", "termination", "independent_reference", "manufacturing", "measurement"];
        let states: serde_json::Map<_,_> = axes.into_iter().map(|axis|
        {
            let state = if matches!(axis, "manufacturing" | "measurement") { "unknown" } else { "not_established" };
            (axis.to_owned(), json!({"state": state, "reason": "이 계획 조회에는 별도 판정 보고서를 선택하지 않았습니다."}))
        }).collect();
        bounded(json!({"profile": PROFILE, "validation_id": self.id, "name": self.name, "created_at": self.created_at,
            "plan_hash": self.definition["sha256"], "report_id": null, "assessment_hash": null, "status": self.lifecycle(project)?.0,
            "cases": cases, "rows": [], "validation_states": states, "assumptions": plan["assumptions"],
            "source_refs": plan["source_refs"], "limitations": plan["limitations"], "manufacturing": null, "measurement": null,
            "budget": display_budget(&plan["budget"])?, "usage": display_budget(&usage)?, "snapshot": self.snapshot,
            "runtime_identity": plan["runtime_identity"], "assessment_engine": plan["assessment_engine"], "criteria": plan["criteria"]}))
    }
}

/// @brief 캠페인 단계를 종료 상태로 간주할 수 있는 경우를 판별한다.
fn terminal(state: &str) -> bool
{
    matches!(state, "completed" | "failed" | "cancelled" | "interrupted")
}

/// @brief 원래 시간을 보존하고 벽시계가 역행한 경우 음의 예약 시간이 나오지 않게 한다.
fn elapsed(started: i64, now: i64) -> u64
{
    now.saturating_sub(started).max(0) as u64
}

/// @brief 누적 예산 원래 값을 유지하면서 기존 공학 단위의 표시 문자열을 만든다.
fn display_budget(value: &Value) -> Result<Value>
{
    let fields = value.as_object().ok_or(Error::Integrity("검증 기록의 예산 목록이 없습니다."))?;
    fields.iter().map(|(name, value)|
    {
        let number = value.as_u64().ok_or(Error::Integrity("검증 기록의 예산은 정수여야 합니다."))?;
        let (unit, text) = if name.ends_with("bytes")
        {
            let (divisor, label) = if number >= 1024_u64.pow(3) { (1024_u64.pow(3), "GiB") } else { (1024_u64.pow(2), "MiB") };
            ("bytes", format!("{} {label}", four_digits(number as f64 / divisor as f64)))
        }
        else if name.ends_with("seconds")
        {
            let text = if number >= 60
            {
                format!("{} min", four_digits(number as f64 / 60.0))
            }
            else
            {
                format!("{number} s")
            };
            ("s", text)
        }
        else
        {
            ("count", number.to_string())
        };
        Ok((name.clone(), json!({"value": number, "unit": unit, "text": text})))
    }).collect::<Result<serde_json::Map<_,_>>>().map(Value::Object)
}

/// @brief 0과 유한 양수를 네 유효 자리로 표시하고 불필요한 소수 0을 생략한다.
fn four_digits(value: f64) -> String
{
    if value == 0.0
    {
        return "0".to_owned();
    }
    let digits = (3 - value.log10().floor() as i32).clamp(0, 12) as usize;
    if digits == 0
    {
        return format!("{value:.0}");
    }
    let text = format!("{value:.digits$}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}
