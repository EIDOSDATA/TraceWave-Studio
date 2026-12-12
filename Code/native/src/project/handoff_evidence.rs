//! @brief 명시 스냅샷의 자료와 같은 원본에서 완료한 작업을 인계 근거로 열거한다.

mod package;
mod rf_reports;

use super::*;
use crate::jobs::CadPurpose;
use measurement_context::published_entry;
use measurement_history::registry_rows;

pub(crate) use package::{HANDOFF_PROFILE, PACKAGE_BUILD, PACKAGE_LIST, PACKAGE_PREVIEW, PACKAGE_READ, PACKAGE_RECEIPT};
pub use package::{DesktopPackageKind, PreparedPackageCopy};

pub(crate) const EVIDENCE_PROFILE: &str = "rfad.handoff-evidence/0.1";
pub(crate) const EVIDENCE_METHOD: &str = "evidence.query";
const MAX_PAGE: usize = 32;
const MAX_SELECTION: usize = 64;
const MAX_RESPONSE: usize = 256 * 1024;

#[derive(Clone, Copy, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind
{
    Alignment,
    Assessment,
    Comparison,
    Material,
    Measurement,
    Network,
    Output,
    Snapshot,
    SolverResult,
    Target,
    VerificationReport,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection
{
    kind: Kind,
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SnapshotRef
{
    snapshot_id: String,
    content_hash: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query
{
    snapshot: SnapshotRef,
    kinds: Vec<Kind>,
    records: Vec<Selection>,
    offset: Value,
    limit: Value,
}

#[derive(Serialize)]
struct Evidence
{
    kind: Kind,
    id: Uuid,
    name: Value,
    listed_in_revision: Uuid,
    status: Value,
    artifact: Value,
    artifact_state: &'static str,
    detail: Value,
}

impl Evidence
{
    fn row(kind: Kind, id: Uuid, revision: Uuid, name: Value, status: Value, artifact: Value, detail: Value) -> Self
    {
        let artifact_state = if kind == Kind::Snapshot {"verified"} else if artifact.is_null() {"none"} else {"registered"};
        Self {kind,id,name,listed_in_revision:revision,status,artifact,artifact_state,detail}
    }
}

impl Project
{
    /// @brief 조합한 근거 선택의 전체 고정 해시와 공개 페이지를 반환한다.
    pub fn handoff_evidence_query(&self, input: &Value) -> Result<Value>
    {
        let query: Query = serde_json::from_value(input.clone())?;
        let kind_filter = query.kinds.iter().copied().collect::<BTreeSet<_>>();
        if kind_filter.len() != query.kinds.len() || query.records.len() > MAX_SELECTION
        {
            return Err(Error::Schema("인계 근거 유형은 한 번씩, 명시 근거는 최대 64개를 선택하십시오."));
        }
        let mut selection = BTreeSet::new();
        for row in query.records
        {
            if !kind_filter.is_empty() && !kind_filter.contains(&row.kind) || !selection.insert((row.kind,identity(&row.id)?))
            {
                return Err(Error::Schema("인계 근거 종류와 필터를 대조하고 각 근거를 한 번 선택하십시오."));
            }
        }
        let offset = query.offset.as_u64().and_then(|value| usize::try_from(value).ok())
            .ok_or(Error::Resource("인계 근거의 페이지 시작 위치가 필요합니다."))?;
        let limit = query.limit.as_u64().and_then(|value| usize::try_from(value).ok()).filter(|value| (1..=MAX_PAGE).contains(value))
            .ok_or(Error::Resource("인계 근거는 한 페이지에서 1~32개를 조회할 수 있습니다."))?;
        let (snapshot,document) = self.handoff_source(&query.snapshot)?;
        let all = self.handoff_index(&snapshot,&document)?;
        let filtered = all.iter().filter(|entry| {
            (kind_filter.is_empty() || kind_filter.contains(&entry.kind))
                && (selection.is_empty() || selection.contains(&(entry.kind,entry.id)))
        }).collect::<Vec<_>>();
        if !selection.is_empty() && filtered.len() != selection.len()
        {
            return Err(Error::Conflict("명시한 스냅샷에 선택 근거가 없습니다."));
        }
        if offset > filtered.len()
        {
            return Err(Error::Resource("인계 근거의 페이지 시작 위치가 범위를 벗어났습니다."));
        }
        let page = &filtered[offset..(offset+limit).min(filtered.len())];
        let next = offset+page.len();
        let mut result = summary(&snapshot,&document,page);
        result["offset"] = json!(offset);
        result["total"] = json!(filtered.len());
        result["index_hash"] = json!(canonical_hash(&json!(filtered))?);
        result["next_offset"] = json!((next < filtered.len()).then_some(next));
        bounded(result)
    }

    fn handoff_source(&self, reference: &SnapshotRef) -> Result<(Value,Value)>
    {
        let id = identity(&reference.snapshot_id)?;
        let digest = reference.content_hash.as_str().filter(|value| crate::archive::valid_digest(value))
            .ok_or(Error::Integrity("인계 스냅샷에 정규 SHA-256이 필요합니다."))?;
        let snapshot = self.registered_snapshot(id)?.filter(|value| value["project_id"] == json!(self.id()))
            .ok_or(Error::Conflict("선택한 프로젝트의 보존 스냅샷이 없습니다."))?;
        if snapshot["content_hash"] != digest
        {
            return Err(Error::Integrity("스냅샷의 인계 원래 해시가 다릅니다."));
        }
        let document = self.frozen_source(&snapshot)?;
        Ok((snapshot,document))
    }

    fn handoff_index(&self, snapshot: &Value, document: &Value) -> Result<Vec<Evidence>>
    {
        let revision = original_id(&document["revision_id"])?;
        let id = original_id(&snapshot["snapshot_id"])?;
        let mut rows = vec![Evidence::row(Kind::Snapshot,id,revision,document["metadata"]["name"].clone(),
            json!("sealed"),snapshot["artifact"].clone(),json!({"content_hash":snapshot["content_hash"],"schema_version":document["schema_version"]}))];
        design_rows(&mut rows,document,revision)?;
        rf_reports::append(self, snapshot, revision, &mut rows)?;
        let origin = self.measurement_publications()?;
        for (collection,kind) in [("records",Kind::Measurement),("alignments",Kind::Alignment),("comparisons",Kind::Comparison)]
        {
            for item in registry_rows(document,collection)?
            {
                let (id,_,reference) = published_entry(&origin,item,collection)?;
                rows.push(Evidence::row(kind,id,revision,item["name"].clone(),json!("recorded"),item["artifact"].clone(),
                    json!({"previous_record_id":item["previous_record_id"],"record_ref":reference})));
            }
        }
        for job in self.state.jobs.values().filter(|job| job.state() == "completed")
        {
            let Some(result) = job.events.last().and_then(|event| event.get("operation_result")) else
            {
                continue;
            };
            let source = &result["snapshot"];
            if source["snapshot_id"] != snapshot["snapshot_id"]
            {
                continue;
            }
            if let Some(row) = completed_work(job,result,revision)?
            {
                if source["project_id"] != snapshot["project_id"] || source["content_hash"] != snapshot["content_hash"]
                    || source["revision_id"] != snapshot["revision_id"]
                {
                    return Err(Error::Integrity("인계 작업의 원본 스냅샷과 봉인 해시가 다릅니다."));
                }
                rows.push(row);
            }
        }
        rows.sort_by_key(|item| (item.kind,item.id));
        if rows.windows(2).any(|pair| (pair[0].kind,pair[0].id) == (pair[1].kind,pair[1].id))
        {
            return Err(Error::Integrity("같은 인계 근거의 유형과 식별자가 중복되었습니다."));
        }
        Ok(rows)
    }
}

fn design_rows(output: &mut Vec<Evidence>, document: &Value, revision: Uuid) -> Result<()>
{
    for item in rows_or_empty(&document["materials"])?
    {
        output.push(Evidence::row(Kind::Material,original_id(&item["id"])?,revision,name(item),json!("recorded"),Value::Null,
            json!({"source_refs":item.get("source_refs").cloned().unwrap_or(json!([])),"model":item["model"],
                "validity_hz":item["validity_hz"],"assumptions":item["assumptions"]})));
    }
    for item in rows_or_empty(&document["targets"])?
    {
        output.push(Evidence::row(Kind::Target,original_id(&item["id"])?,revision,name(item),json!("not_evaluated_here"),
            Value::Null,json!({"source_refs":item.get("source_refs").cloned().unwrap_or(json!([]))})));
    }
    let library = &document["extensions"][NETWORK_LIBRARY];
    for item in rows_or_empty(&library["datasets"])?
    {
        output.push(Evidence::row(Kind::Network,original_id(&item["id"])?,revision,item["name"].clone(),item["kind"].clone(),
            item["dataset"].clone(),json!({"original":item["raw"],"normalized_hdf5":item["normalized_hdf5"],
                "library_created_revision":item["created_revision"]})));
    }
    for item in rows_or_empty(&library["assessments"])?
    {
        output.push(Evidence::row(Kind::Assessment,original_id(&item["id"])?,revision,item["name"].clone(),item["status"].clone(),
            item["artifact"].clone(),json!({"dataset_id":item["dataset_id"],"target_revision_id":item["target_revision_id"]})));
    }
    Ok(())
}

fn completed_work(job: &Job, result: &Value, revision: Uuid) -> Result<Option<Evidence>>
{
    let (method,format) = match &job.operation
    {
        Operation::Cad {purpose:CadPurpose::Geometry,..} => ("geometry.build",Value::Null),
        Operation::Cad {purpose:CadPurpose::Step,..} => ("export.build",json!("step")),
        Operation::DrawingBuild {input} | Operation::PcbBoardBuild {input} | Operation::PcbFootprintBuild {input}
            | Operation::PcbCamBuild {input} =>
            ("export.build",input["format"].clone()),
        Operation::DrawingVerify {..} | Operation::CadVerify {..}
            | Operation::PcbBoardVerify {..} | Operation::PcbFootprintVerify {..} | Operation::PcbCamVerify {..} =>
            ("export.verify",Value::Null),
        Operation::SolverRun {..} =>
        {
            let artifact = &result["normalized_result"];
            if !artifact.is_object() || result["artifact_id"] != json!(job.run_id)
            {
                return Err(Error::Integrity("인계할 정규 해석 결과의 실행 자료가 다릅니다."));
            }
            let label = result["snapshot"]["description"].as_str().filter(|name| !name.is_empty()).unwrap_or("보존 해석 결과");
            return Ok(Some(Evidence::row(Kind::SolverResult,job.run_id,revision,json!(label),json!("computed"),artifact.clone(),
                json!({"profile":result["profile"]}))));
        }
        _ => return Ok(None),
    };
    let artifacts = result.get("artifacts").cloned().unwrap_or(json!([]));
    Ok(Some(Evidence::row(Kind::Output,job.id,revision,json!(method),json!("completed"),Value::Null,
        json!({"format":format,"artifacts":artifacts}))))
}

fn identity(text: &str) -> Result<Uuid>
{
    Uuid::parse_str(text).ok().filter(|id| id.to_string() == text).ok_or(Error::Schema("정규 근거 UUID가 필요합니다."))
}

fn original_id(value: &Value) -> Result<Uuid>
{
    value.as_str().and_then(|text| identity(text).ok()).ok_or(Error::Integrity("봉인 근거의 원래 식별자가 없습니다."))
}

fn rows_or_empty(value: &Value) -> Result<&[Value]>
{
    if value.is_null()
    {
        return Ok(&[]);
    }
    value.as_array().map(Vec::as_slice).ok_or(Error::Integrity("봉인 근거의 원래 목록이 배열이 아닙니다."))
}

fn name(value: &Value) -> Value
{
    json!(["name","label"].into_iter().find_map(|key| value[key].as_str().filter(|text| !text.is_empty())).unwrap_or("이름 미정"))
}

fn summary(snapshot: &Value, document: &Value, items: impl Serialize) -> Value
{
    json!({"profile":EVIDENCE_PROFILE,"project_id":document["project_id"],"project_name":document["metadata"]["name"],
        "revision_id":document["revision_id"],"snapshot_id":snapshot["snapshot_id"],"content_hash":snapshot["content_hash"],"items":items,
        "scope":{"source":"explicit_snapshot","solver_results":"same_snapshot_only","physics_recomputed":false,
            "manufacturing_acceptance":"not_established","measurement_acceptance":"not_established"}})
}

fn bounded(value: Value) -> Result<Value>
{
    if canonical_bytes(&value)?.len() > MAX_RESPONSE
    {
        return Err(Error::Resource("인계 근거 응답은 256 KiB까지 제공합니다. 페이지를 줄이십시오."));
    }
    Ok(value)
}
