//! @brief 저장 조건, 해석 작업과 봉인 보고서의 목록 행을 구성한다.

use super::*;

impl<'a> Activity<'a>
{
    /// @brief 필요한 종류와 소유 기록만 선택하고 현재 개정을 과거 원본에 대입하지 않는다.
    pub(super) fn entries(&mut self, category: Category, selected: Option<(Kind,Uuid)>) -> Result<Vec<Entry<'a>>>
    {
        let matches = |kind: Kind,id| (category == Category::All || category == kind.category())
            && selected.is_none_or(|entry| entry == (kind,id));
        let mut entries = Vec::new();
        if matches!(category,Category::All | Category::Settings)
            && selected.is_none_or(|(kind,_)| kind == Kind::Condition)
        {
            for (id,(record,revision)) in self.named_conditions()?
            {
                if matches(Kind::Condition,id)
                {
                    let row = json!({"kind":Kind::Condition.name(),"id":id,"name":record["name"],"state":"recorded",
                        "revision_id":record["revision_id"],"record_revision_id":revision,"snapshot_id":null,"time":null});
                    entries.push(Entry {kind:Kind::Condition,id,row,snapshot:None,record:Record::Condition(record)});
                }
            }
        }
        for job in self.project.state.jobs.values()
        {
            let (kind,name) = match &job.operation
            {
                Operation::SolverPlan {..} => (Kind::Plan,"해석 계획 조건"),
                Operation::SolverPrepare {..} => (Kind::Prepare,"해석 준비"),
                Operation::SolverRun {..} => (Kind::Run,"해석 실행"),
                _ => continue,
            };
            if !matches(kind,job.id)
            {
                continue;
            }
            let event = job.events.last().ok_or(Error::Integrity("해석 작업의 상태 기록이 없습니다."))?;
            let plan = self.job_plan(job)?;
            let label = self.results.get(&job.run_id).map_or_else(|| name.to_owned(),|result| result_label(result,&plan));
            entries.push(Entry::recorded(kind,job.id,&json!(label),&json!(job.state()),&plan["snapshot"],
                &event["timestamp"],Record::Job(job,Rc::clone(&plan))));
        }
        if matches!(category,Category::All | Category::Report)
        {
            self.report_entries(&matches,&mut entries)?;
        }
        Ok(entries)
    }

    fn named_conditions(&self) -> Result<BTreeMap<Uuid,(Value,Value)>>
    {
        let mut named = BTreeMap::new();
        for record in super::super::solver_conditions::records(&self.current)
        {
            named.insert(identity(&record["id"])?,(record.clone(),self.current["revision_id"].clone()));
        }
        let archived = original_edit_commands(&self.project.root)?;
        for (id,record) in archived
        {
            if record["project_id"] == json!(self.project.id())
            {
                condition(&mut named,id,&record["command"],&record["new_revision"])?;
            }
        }
        for record in self.project.edit_receipts()
        {
            if let Some(super::super::NativeCommand::Design {forward,..}) = &record.native_command
                && record.history_action.is_none()
            {
                condition(&mut named,record.command_id,forward,&json!(record.receipt.new_revision))?;
            }
        }
        Ok(named)
    }

    /// @brief 접수한 준비 참조의 해시와 당시 선택한 계산 계획의 개정을 검증한다.
    pub(super) fn job_plan(&mut self, job: &Job) -> Result<Rc<Value>>
    {
        match &job.operation
        {
            Operation::SolverPlan {plan} =>
            {
                self.check_plan(plan)?;
                if job.state() == "completed"
                {
                    let registered = self.plan(&job.events.last().ok_or(Error::Integrity("계획의 완료 이벤트가 없습니다."))?
                        ["operation_result"]["analysis_plan"])?;
                    if registered.as_ref() != plan
                    {
                        return Err(Error::Integrity("접수한 원래 계획과 완료한 봉인 계획이 다릅니다."));
                    }
                    return Ok(registered);
                }
                Ok(Rc::new(plan.clone()))
            }
            Operation::SolverPrepare {analysis_plan,..} => self.plan(analysis_plan),
            Operation::SolverRun {prepared_plan,..} =>
            {
                let prepared = self.project.read_solver_artifact(prepared_plan)?;
                let plan = self.plan(&prepared["analysis_plan"])?;
                if prepared["prepared_plan_id"] != prepared_plan["prepared_plan_id"] || prepared["snapshot"] != plan["snapshot"]
                {
                    return Err(Error::Integrity("실행에 기록한 준비와 계획의 식별자 또는 개정이 다릅니다."));
                }
                Ok(plan)
            }
            _ => Err(Error::Integrity("선택 작업이 해석 계획을 사용하지 않습니다.")),
        }
    }

    fn plan(&mut self, reference: &Value) -> Result<Rc<Value>>
    {
        let id = identity(&reference["plan_id"])?;
        if let Some(existing) = self.plans.get(&id)
        {
            if reference["content_hash"] != json!(canonical_hash(existing)?)
            {
                return Err(Error::Integrity("등록한 계획과 작업이 요청한 계획의 해시가 다릅니다."));
            }
            return Ok(Rc::clone(existing));
        }
        let plan = self.project.read_solver_artifact(reference)?;
        self.check_plan(&plan)?;
        if plan["plan_id"] != json!(id)
        {
            return Err(Error::Integrity("준비에 사용한 계획의 원래 식별자가 다릅니다."));
        }
        let plan = Rc::new(plan);
        self.plans.insert(id,Rc::clone(&plan));
        Ok(plan)
    }

    fn check_plan(&self, plan: &Value) -> Result<()>
    {
        if plan["snapshot"]["project_id"] != json!(self.project.id())
        {
            return Err(Error::Integrity("기록에 연결한 해석 계획의 소유 프로젝트가 다릅니다."));
        }
        Ok(())
    }
}

/// @brief 공개 합성 참조 이름에 실제 사용한 격자 수준을 넣어 사용자 PCB 실행과 구분한다.
pub(super) fn result_label(result: &Published, plan: &Value) -> String
{
    if result.operation["profile"] == crate::solver::NATIVE_REFERENCE_PROFILE
    {
        let grid = plan["case"]["mesh"]["interior_grid_mm"].as_f64();
        let level = [3.0,2.5,2.0].into_iter().position(|step| Some(step) == grid);
        let reference = level.map_or_else(|| "PEC 다이폴 합성 검증".to_owned(),|index| {
            format!("PEC 다이폴 합성 검증 (격자 수준 {})",index+1)
        });
        return result.label_with(&reference);
    }
    result.label()
}

fn condition(named: &mut BTreeMap<Uuid,(Value,Value)>, id: Uuid, command: &Value, revision: &Value) -> Result<()>
{
    let command = if command["type"] == "pcb.features.replay" {&command["payload"]["command"]} else {command};
    if command["type"] == "solver.conditions.insert"
    {
        let record = &command["payload"]["record"];
        if identity(&record["id"])? == id
        {
            named.insert(id,(record.clone(),revision.clone()));
        }
    }
    Ok(())
}
