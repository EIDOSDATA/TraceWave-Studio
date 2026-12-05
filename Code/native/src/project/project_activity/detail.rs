//! @brief 선택 기록의 원본과 실제 등록 결과를 연결해 고정 참조를 반환한다.

use super::*;
use crate::solver::{NATIVE_PCB_PROFILE, NATIVE_REFERENCE_PROFILE};

type Links = Vec<(Uuid,Value)>;

impl Activity<'_>
{
    /// @brief 연결 목록에 있는 결과만 당시 봉인 개정과 같은 자료로 연다.
    pub(super) fn record_detail(&mut self, entry: Entry<'_>, pin: Option<Uuid>) -> Result<Value>
    {
        let snapshot = entry.snapshot.as_ref().unwrap_or(&Value::Null);
        let mut links = Links::new();
        let (body,relation) = match &entry.record
        {
            Record::Condition(record) =>
            {
                self.condition_links(&entry,record,&mut links)?;
                (record.clone(),"same_saved_settings")
            }
            Record::Job(job,plan) => (self.job_detail(entry.kind,job,plan,&mut links)?,"recorded"),
            Record::Study(study) =>
            {
                let report = self.project.read_study_assessment(study)?
                    .ok_or(Error::MissingArtifact("선택한 연구의 봉인 판정 자료를 찾을 수 없습니다."))?;
                for id in rows(&report["case_result_ids"])
                {
                    link(&mut links,identity(id)?,Value::Null);
                }
                (report,"recorded")
            }
            Record::Rf(campaign,reference) =>
            {
                let report = self.rf_detail(entry.id,*campaign,reference,snapshot)?;
                for case in rows(&report["cases"])
                {
                    for item in [case,&case["postprocess_evidence"]]
                    {
                        if item["source"].is_object()
                        {
                            link(&mut links,identity(&item["source"]["artifact_id"])?,item["pin"].clone());
                        }
                    }
                }
                (report,"recorded")
            }
            Record::Handoff(package) =>
            {
                let mut report = self.handoff_detail(package,snapshot)?;
                let items = rows(&report["items"]);
                for item in items.iter().filter(|item| item["kind"] == "solver_result")
                {
                    let id = identity(&item["id"])?;
                    let published = self.results.get(&id)
                        .ok_or(Error::Integrity("인계한 결과가 원래 프로젝트 결과 목록에 없습니다."))?;
                    if published.operation["normalized_result"] != item["artifact"]
                    {
                        return Err(Error::Integrity("인계한 결과와 실제 게시한 정규 자료가 다릅니다."));
                    }
                    link(&mut links,id,Value::Null);
                }
                let display: Vec<_> = items.iter().take(100).map(|row| json!({"kind":row["kind"],"name":row["name"],
                    "status":row["status"],"copy_state":row["copy_state"]})).collect();
                report["item_count"] = json!(items.len());
                report["items"] = json!(display);
                report["package"] = serde_json::to_value(package)?;
                (report,"recorded")
            }
        };
        let mut published_links = Vec::new();
        for (id,original_pin) in links
        {
            let result = self.results.get(&id).copied().ok_or(Error::Integrity("기록의 원래 결과가 이 프로젝트에 없습니다."))?;
            if !snapshot.is_null() && result.operation["snapshot"] != *snapshot
            {
                return Err(Error::Integrity("기록과 원래 결과의 고정 개정이 다릅니다."));
            }
            let has_evidence = result.operation["profile"] == NATIVE_PCB_PROFILE;
            if has_evidence || result.operation["profile"] == NATIVE_REFERENCE_PROFILE
            {
                let plan = self.job_plan(result.job)?;
                let label = super::entries::result_label(&result,&plan);
                published_links.push(json!({"artifact_id":id,"name":label,"pin":original_pin,"has_evidence":has_evidence}));
            }
        }
        if let Some(pin) = pin
        {
            let result = published_links.iter().find(|link| link["artifact_id"] == json!(pin))
                .ok_or(Error::MissingArtifact("선택한 기록에 연결된 결과가 아닙니다."))?;
            let source = json!({"kind":"solver","artifact_id":pin});
            if !result["pin"].is_null()
            {
                self.project.pinned_source(&source,&result["pin"])?;
            }
            let pin = self.project.describe_result(&source)?["pin"].clone();
            return Ok(json!({"source":source,"pin":pin,"has_evidence":result["has_evidence"]}));
        }
        Ok(json!({"row":entry.row,"snapshot":entry.snapshot,"body":body,"links":published_links,"relation":relation}))
    }

    fn condition_links(&mut self, entry: &Entry, record: &Value, links: &mut Links) -> Result<()>
    {
        let candidates: Vec<_> = self.results.values().filter(|result| {
            let revision = &result.operation["snapshot"]["revision_id"];
            *revision == entry.row["revision_id"] || *revision == entry.row["record_revision_id"]
        }).copied().collect();
        for result in candidates
        {
            let plan = self.job_plan(result.job)?;
            if plan["snapshot"] == result.operation["snapshot"]
                && super::super::solver_conditions::recorded_settings(&plan["case"]) == &record["settings"]
                && super::super::solver_conditions::records(&plan["source_semantics"]).contains(record)
            {
                link(links,result.job.run_id,Value::Null);
            }
        }
        Ok(())
    }

    fn job_detail(&self, kind: Kind, job: &Job, plan: &Value, links: &mut Links) -> Result<Value>
    {
        let event = job.events.last().ok_or(Error::Integrity("해석 작업의 마지막 상태 기록이 없습니다."))?;
        let (budget,mode) = match &job.operation
        {
            Operation::SolverPlan {..} => (Value::Null,Value::Null),
            Operation::SolverPrepare {budget_seconds,..} => (json!({"timeout_seconds":budget_seconds}),Value::Null),
            Operation::SolverRun {budget_seconds,raw_result_id,..} =>
            {
                let mode = if raw_result_id.is_some() {"postprocess_only"} else {"solve_and_postprocess"};
                (json!({"timeout_seconds":budget_seconds}),json!(mode))
            }
            _ => return Err(Error::Integrity("등록한 해석 작업 종류가 다릅니다.")),
        };
        if kind == Kind::Run
        {
            if job.state() == "completed"
            {
                let result = self.results.get(&job.run_id).ok_or(Error::Integrity("완료 결과가 목록에 등록되어 있지 않습니다."))?;
                if result.operation != &event["operation_result"] || result.operation["snapshot"] != plan["snapshot"]
                {
                    return Err(Error::Integrity("완료 결과와 원래 계산 계획의 봉인 개정이 다릅니다."));
                }
                link(links,job.run_id,Value::Null);
            }
        }
        else
        {
            let prepared = &event["operation_result"]["prepared_plan"];
            for result in self.results.values().filter(|result| result.operation["snapshot"] == plan["snapshot"])
            {
                let Operation::SolverRun {prepared_plan,..} = &result.job.operation else
                {
                    return Err(Error::Integrity("결과의 원래 준비 작업 참조가 없습니다."));
                };
                if kind == Kind::Prepare
                {
                    if prepared == prepared_plan
                    {
                        link(links,result.job.run_id,Value::Null);
                    }
                }
                else
                {
                    let published = self.project.read_solver_artifact(prepared_plan)?;
                    if published["snapshot"] != plan["snapshot"]
                    {
                        return Err(Error::Integrity("해석 결과의 준비와 목록의 스냅샷이 다릅니다."));
                    }
                    if published["analysis_plan"]["plan_id"] == plan["plan_id"]
                        && published["analysis_plan"]["content_hash"] == json!(canonical_hash(plan)?)
                    {
                        link(links,result.job.run_id,Value::Null);
                    }
                }
            }
        }
        let events: Vec<_> = job.events.iter().map(|event| {
            json!({"seq":event["seq"],"timestamp":event["timestamp"],"state":event["state"],"phase":event["phase"]})
        }).collect();
        Ok(json!({"method":kind.method(),"plan_id":plan["plan_id"],
            "settings":super::super::solver_conditions::recorded_settings(&plan["case"]),"budget":budget,
            "execution_mode":mode,"error":event["error"],"execution_cost":event["execution_cost"],"events":events}))
    }
}

fn link(links: &mut Links, id: Uuid, pin: Value)
{
    if let Some((_,existing)) = links.iter_mut().find(|(linked,_)| *linked == id)
    {
        *existing = pin;
    }
    else
    {
        links.push((id,pin));
    }
}
