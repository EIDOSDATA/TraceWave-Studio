//! @brief 설계 스윕의 원래 사양과 스냅샷을 쓰고 재시작 뒤 검증한다.

use super::execution::{SweepRun, SweepOutcome};
use super::tolerance::usable_axes;
use super::*;
use crate::project::network_import::reference as seal_reference;
use crate::project::result_conditions::display_significant_number;
use crate::project::study::StudyCreate;

const DEFINITION: &str = "rfad.design-sweep-definition/0.1";
const GRID_INPUT_SCHEMA: &str = "tracewave.grid-sweep-inputs/0.1";
const GRID_INPUT_LIMIT: u64 = 8 * 1024 * 1024;
const MESSAGE: &str = "원본과 입력을 고정했습니다. 실행을 별도로 선택하십시오.";

/// @brief 저장 종류를 고정하고 기존 레코드의 생략된 종류를 외부 회로로 읽는다.
#[derive(Clone, Copy, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all="snake_case")]
pub(super) enum SweepKind
{
    #[default]
    CircuitSweep,
    NumericalStudy,
    GridSweep,
}

impl SweepKind
{
    fn is_circuit(&self) -> bool
    {
        *self == Self::CircuitSweep
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub(in crate::project) struct SavedDesignSweep
{
    #[serde(default,skip_serializing_if="SweepKind::is_circuit")]
    pub(super) kind: SweepKind,
    name: String,
    created_at: i64,
    pub(super) count: usize,
    pub(super) disk_bytes: u64,
    pub(in crate::project) snapshot: Value,
    pub(super) definition: Value,
    #[serde(default)]
    pub(super) run: SweepRun,
}

impl SavedDesignSweep
{
    pub(in crate::project) fn has_active_work(&self) -> bool
    {
        self.run.status.active()
    }

    pub(super) fn counts(&self) -> Value
    {
        let mut completed = 0;
        let mut failed = 0;
        let mut skipped = 0;
        for outcome in self.run.records.values().map(|row| row.outcome)
        {
            match outcome
            {
                SweepOutcome::Completed => completed += 1,
                SweepOutcome::Failed => failed += 1,
                SweepOutcome::Skipped => skipped += 1,
            }
        }
        let running = usize::from(self.run.status.active() && self.run.native_candidate.as_ref().and_then(|case| case.owner).is_some());
        json!({"total":self.count,"completed":completed,"failed":failed,
            "pending":self.count.saturating_sub(completed+failed+skipped+running),"running":running,"skipped":skipped})
    }
}

impl Project
{
    /// @brief 검토한 원래 스윕을 프로젝트 편집과 별개의 불변 정의로 기록한다.
    pub(crate) fn create_design_sweep(&mut self, request: StudyCreate<'_>, review_hash: &Value, executable: Option<&Path>, now: i64) -> Result<Value>
    {
        let key = external_key(request.epoch,request.key)?;
        if let Some(record) = self.state.study_receipts.get(&key)
        {
            check_cached_request(record.expires_at,&record.digest,&request.digest,now)?;
            return Ok(record.response.clone());
        }
        self.reject_other_response_key(key,&request.digest,now)?;
        if self.state.receipts.contains_key(&key) || self.state.jobs.contains_key(&key)
        {
            return Err(Error::Conflict("같은 요청 키를 다른 명령에 사용할 수 없습니다."));
        }
        self.check_epoch(request.epoch,now)?;
        if self.state.design_sweeps.len() >= MAX_STUDIES || self.receipt_count() >= MAX_RECEIPTS
        {
            return Err(Error::Resource("스윕 또는 영수증의 보존 상한을 초과했습니다."));
        }
        if review_hash.as_str().is_none_or(|digest| {
            digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        })
        {
            return Err(Error::Integrity("스윕 검토의 SHA-256 형식이 올바르지 않습니다."));
        }
        let original = request.specification;
        let prepared = self.prepare_design_sweep(&json!({"expected_revision":request.expected,"specification":original}),executable)?;
        let PreparedSweep {review,document,specification,network,engine,runtime,grid_inputs} = prepared;
        let kind: SweepKind = serde_json::from_value(specification["type"].clone())?;
        if review["review_hash"] != *review_hash
        {
            return Err(Error::Conflict("원본/입력/실행 환경이 검토 뒤 바뀌었습니다."));
        }
        let name = specification["name"].as_str().expect("검토한 스윕 이름").to_owned();
        let count = review["candidate_count"].as_u64().expect("검토한 후보 수") as usize;
        let revision = request.expected;
        let snapshot = self.snapshot_reference(revision,&document,Uuid::new_v4(),&format!("명시적 연구: {name}"),now)?;
        let id = Uuid::new_v4();
        let study_path = format!("{}/sweeps/{id}",self.api_path()?);
        let source = canonical_bytes(&engine)?;
        let source_path = format!("{}/host-calculation-sources/{}.json",self.api_path()?,sha256(&source));
        let calculation_source = seal_reference(&source_path,&source);
        let disk = specification["budget"]["disk_bytes"].as_u64().expect("검토한 디스크 예산");
        let mut definition = json!({"schema":DEFINITION,"study_id":id,"snapshot":snapshot,
            "original_specification":original,"specification":specification,"network":network,"runtime_identity":runtime,
            "engine_identity":engine,"calculation_source":calculation_source,"candidate_count":count,"review_hash":review_hash});
        let grid_inputs = grid_inputs.map(|rows| canonical_bytes(&json!({"schema":GRID_INPUT_SCHEMA,"study_id":id,
            "revision_id":revision,"source_hash":snapshot["content_hash"],"rows":rows}))).transpose()?;
        let grid_path = format!("{study_path}/planned-inputs.json");
        if let Some(bytes) = &grid_inputs
        {
            if bytes.len() as u64 > GRID_INPUT_LIMIT
            {
                return Err(Error::Resource("설계 후보의 봉인 입력이 8 MiB를 초과했습니다."));
            }
            definition["grid_inputs"] = seal_reference(&grid_path,bytes);
        }
        let definition = canonical_bytes(&definition)?;
        let disk_bytes = definition.len() as u64 + snapshot["artifact"]["bytes"].as_u64().expect("검토한 스냅샷 바이트")
            + source.len() as u64 + grid_inputs.as_ref().map_or(0,|bytes| bytes.len() as u64);
        if disk_bytes > disk
        {
            return Err(Error::Resource("정의와 원본 보존 비용이 지정한 디스크 예산을 초과했습니다."));
        }
        self.seal_project_source(&source_path,&source)?;
        self.seal_snapshot(&snapshot,&document)?;
        if let Some(bytes) = &grid_inputs
        {
            self.seal_project_source(&grid_path,bytes)?;
        }
        let definition_path = format!("{study_path}/definition.json");
        self.seal_project_source(&definition_path,&definition)?;
        let entry = SavedDesignSweep {kind,name,created_at:now,count,disk_bytes,snapshot:snapshot.clone(),
            definition:seal_reference(&definition_path,&definition),run:SweepRun::default()};
        let response = json!({"study_id":id,"state":"ready","snapshot":snapshot,"review_hash":review_hash});
        let mut state = self.state.clone();
        state.design_sweeps.insert(id,entry);
        state.study_receipts.insert(key,ResponseReceipt {digest:request.digest,expires_at:now+RETENTION_SECONDS,response:response.clone()});
        self.publish_state(state)?;
        Ok(response)
    }

    /// @brief 현재 프로젝트의 스윕 등록을 생성 시각 순으로 조회한다.
    pub fn design_sweep_list(&self) -> Result<Value>
    {
        let mut entries: Vec<_> = self.state.design_sweeps.iter().collect();
        entries.sort_unstable_by_key(|(id,entry)| std::cmp::Reverse((entry.created_at,*id)));
        bounded(json!({"profile":DESIGN_SWEEP_PROFILE,"studies":entries.iter().map(|(id,entry)| {
            json!({"study_id":id,"name":entry.name,"type":entry.kind,"state":entry.run.status,
                "created_at":entry.created_at,"counts":entry.counts()})
        }).collect::<Vec<_>>() }))
    }

    /// @brief 현재 편집본과 독립된 봉인 정의·원문·예산을 조회한다.
    pub fn design_sweep_get(&self, id: Uuid, executable: Option<&Path>) -> Result<Value>
    {
        let entry = self.design_sweep(id)?;
        let (definition,document) = self.design_sweep_baseline(id,entry)?;
        let specification = &definition["specification"];
        let budget = &specification["budget"];
        let usage = json!({"native_solves":entry.run.native_solves,"wall_seconds":entry.run.wall_seconds,"disk_bytes":entry.disk_bytes+entry.run.bytes});
        let network = &definition["network"];
        let labels = variable_labels(&document,&network["circuit"]);
        let targets = document["targets"].as_array().into_iter().flatten().filter_map(|row| {
            specification["target_ids"].as_array()?.contains(&row["id"]).then(|| json!({"id":row["id"],"name":row["name"]}))
        }).collect::<Vec<_>>();
        let tolerance = usable_axes(specification).iter().map(|axis| {
            json!({"id":axis["id"],"kind":axis["kind"],"unit":axis["values"][0]["display_unit"]})
        }).collect::<Vec<_>>();
        let mut actions = self.sweep_actions(entry,budget,&definition,executable);
        actions["rank"] = json!(!targets.is_empty() && entry.counts()["completed"].as_u64().is_some_and(|count| count > 0));
        bounded(json!({"profile":DESIGN_SWEEP_PROFILE,"study_id":id,"name":entry.name,"type":entry.kind,
            "snapshot":entry.snapshot,"state":entry.run.status,"counts":entry.counts(),"current_job_id":self.sweep_job_id(entry),"created_at":entry.created_at,
            "message":entry.run.message.as_deref().unwrap_or(MESSAGE),"source_revision_matches_current":entry.snapshot["revision_id"] == json!(self.head()),
            "specification":specification,"original_specification":definition["original_specification"],"current_candidate":entry.run.records.len(),
            "budget_usage":usage,"budget_display":budget_display(budget,&["wall_seconds","ram_bytes","disk_bytes"]),
            "usage_display":budget_display(&usage,&["native_solves","wall_seconds","disk_bytes"]),"variable_labels":labels,
            "ranking_targets":targets,"ranking_tolerance_available":!tolerance.is_empty(),"ranking_tolerance_axes":tolerance,
            "allowed_actions":actions,
            "stop_reason":entry.run.stop_reason,"convergence_status":"not_established","physical_validation":"not_established"}))
    }

    /// @brief 후보 파일을 모두 읽지 않고 기록된 대기 상태를 반환한다.
    pub(crate) fn design_sweep_progress(&self, id: Uuid) -> Result<Value>
    {
        let entry = self.design_sweep(id)?;
        Ok(json!({"study_id":id,"state":entry.run.status,"counts":entry.counts(),
            "message":entry.run.message.as_deref().unwrap_or(MESSAGE),"current_job_id":self.sweep_job_id(entry),"recorded_stop_reason":entry.run.stop_reason}))
    }

    fn sweep_job_id(&self, entry: &SavedDesignSweep) -> Option<Uuid>
    {
        if !entry.run.status.active()
        {
            return None;
        }
        let owner = entry.run.native_candidate.as_ref()?.owner?;
        self.state.jobs.get(&owner).map(|job| job.id)
    }

    pub(super) fn design_sweep(&self, id: Uuid) -> Result<&SavedDesignSweep>
    {
        self.state.design_sweeps.get(&id).ok_or(Error::Conflict("현재 프로젝트의 연구를 찾을 수 없습니다."))
    }

    pub(super) fn design_sweep_baseline(&self, id: Uuid, entry: &SavedDesignSweep) -> Result<(Value,Value)>
    {
        let prefix = self.api_path()?;
        if entry.definition["uri"] != format!("{prefix}/sweeps/{id}/definition.json")
        {
            return Err(Error::Integrity("연구 정의가 소유 프로젝트 경로 밖에 있습니다."));
        }
        let raw = self.read_artifact_reference(&entry.definition, 512 * 1024)?;
        let mut definition: Value = serde_json::from_slice(&raw).map_err(|_| Error::Integrity("봉인 연구 정의의 JSON이 다릅니다."))?;
        if canonical_bytes(&definition)? != raw || definition["study_id"] != json!(id) || definition["schema"] != DEFINITION
            || definition["snapshot"] != entry.snapshot || definition["candidate_count"] != entry.count
            || definition["specification"]["name"] != entry.name || definition["specification"]["type"] != json!(entry.kind)
        {
            return Err(Error::Integrity("연구 정의와 기록이 일치하지 않습니다."));
        }
        let engine = canonical_bytes(&definition["engine_identity"])?;
        let source = &definition["calculation_source"];
        if source["uri"] != format!("{prefix}/host-calculation-sources/{}.json",sha256(&engine))
            || self.read_artifact_reference(source,64 * 1024)? != engine
        {
            return Err(Error::Integrity("스윕의 봉인 계산 원문이 다릅니다."));
        }
        let revision = super::preview_input::identity(&entry.snapshot["revision_id"])?;
        let snapshot_id = super::preview_input::identity(&entry.snapshot["snapshot_id"])?;
        let uri = format!("snapshots/{revision}/{snapshot_id}/project.json");
        let artifact = &entry.snapshot["artifact"];
        if artifact["uri"] != uri || entry.snapshot["project_id"] != json!(self.id())
        {
            return Err(Error::Integrity("스윕의 소유 스냅샷 식별자가 다릅니다."));
        }
        let path = self.root.join(&uri).canonicalize()?;
        if !path.starts_with(&self.root)
        {
            return Err(Error::Integrity("연구 스냅샷의 원문이 소유 프로젝트 밖에 있습니다."));
        }
        let grid_bytes = if entry.kind == SweepKind::GridSweep
        {
            let grid = &definition["grid_inputs"];
            if grid["uri"] != format!("{prefix}/sweeps/{id}/planned-inputs.json")
            {
                return Err(Error::Integrity("설계 후보 입력이 소유 연구 경로 밖에 있습니다."));
            }
            let bytes = self.read_artifact_reference(grid,GRID_INPUT_LIMIT)?;
            let manifest: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Integrity("설계 후보 입력의 JSON이 다릅니다."))?;
            if canonical_bytes(&manifest)? != bytes || manifest["schema"] != GRID_INPUT_SCHEMA || manifest["study_id"] != json!(id)
                || manifest["revision_id"] != json!(revision) || manifest["source_hash"] != entry.snapshot["content_hash"]
                || manifest["rows"].as_array().is_none_or(|rows| rows.len() != entry.count
                    || rows.iter().enumerate().any(|(index,row)| row["ordinal"] != index))
            {
                return Err(Error::Integrity("봉인 설계 후보 입력이 기준 개정 또는 후보 순서와 다릅니다."));
            }
            definition["grid_input_rows"] = manifest["rows"].clone();
            bytes.len() as u64
        }
        else
        {
            0
        };
        let file = read_limited(&path,MAX_DOCUMENT_BYTES)
            .map_err(|error| match error {Error::Resource(_) => Error::Integrity("봉인 스냅샷의 크기가 다릅니다."),_ => error})?;
        let document: Value = serde_json::from_slice(&file).map_err(|_| Error::Integrity("봉인 스냅샷의 JSON이 다릅니다."))?;
        if canonical_bytes(&document)? != file || artifact["bytes"] != file.len() || artifact["sha256"] != sha256(&file)
            || entry.snapshot["content_hash"] != canonical_hash(&document)?
            || document_ids(&document)? != (self.id(),revision)
            || entry.disk_bytes != raw.len() as u64 + file.len() as u64 + engine.len() as u64 + grid_bytes
        {
            return Err(Error::Integrity("스윕의 봉인 스냅샷 바이트가 다릅니다."));
        }
        let network = &definition["network"];
        let input = &definition["specification"]["network"];
        if entry.kind == SweepKind::CircuitSweep
        {
            if !definition["runtime_identity"].is_null()
            {
                return Err(Error::Integrity("외부 회로 스윕에 네이티브 런타임이 포함되었습니다."));
            }
            let selected = self.design_sweep_circuit(&document,super::preview_input::identity(&input["dataset_id"])?,
                super::preview_input::identity(&input["circuit_id"])?)?;
            if ["dataset","entry","circuit"].iter().any(|key| network[*key] != selected[*key])
            {
                return Err(Error::Integrity("스윕의 봉인 회로 또는 복소 부하가 다릅니다."));
            }
        }
        else if !input.is_null() || !network.is_null()
        {
            return Err(Error::Integrity("수치 연구 정의에 외부 회로 또는 복소 부하가 기록되었습니다."));
        }
        Ok((definition,document))
    }
}

fn variable_labels(document: &Value, circuit: &Value) -> Value
{
    let mut labels = serde_json::Map::new();
    if let Some(parameters) = document["parameters"].as_object()
    {
        labels.extend(parameters.iter().map(|(id,row)| (format!("parameter:{id}"),row["name"].clone())));
    }
    labels.extend(NUMERICAL_FIELDS.iter().map(|row| (format!("solver_setting:{}",row.id),json!(row.label))));
    for row in circuit["elements"].as_array().into_iter().flatten()
    {
        if let (Some(id),Some(name)) = (row["id"].as_str(),row["name"].as_str())
        {
            labels.insert(format!("circuit_value:{id}"),json!(format!("{name} 값")));
            labels.insert(format!("circuit_state:{id}"),json!(format!("{name} 실장 상태")));
        }
    }
    Value::Object(labels)
}

fn budget_display(values: &Value, keys: &[&str]) -> Value
{
    Value::Object(keys.iter().filter_map(|key| {
        let value = values[*key].as_f64()?;
        let (scale,unit) = if key.ends_with("_bytes")
        {
            [(1_073_741_824.,"GiB"),(1_048_576.,"MiB"),(1024.,"KiB")].into_iter()
                .find(|(scale,_)| value >= *scale).unwrap_or((1.,"B"))
        }
        else if *key == "wall_seconds"
        {
            [(3600.,"h"),(60.,"min")].into_iter().find(|(scale,_)| value >= *scale).unwrap_or((1.,"s"))
        }
        else
        {
            (1.,"회")
        };
        Some(((*key).to_owned(),json!({"text":display_significant_number(value/scale,6),"unit":unit})))
    }).collect())
}
