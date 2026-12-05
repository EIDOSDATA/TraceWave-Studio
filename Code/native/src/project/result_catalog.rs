//! @brief 보존 개정, 받은 스냅샷과 완료 결과의 고정 선택 목록을 제공한다.

use super::*;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const MAX_PAGE: usize = 25;
const MAX_RESPONSE: usize = 128 * 1024;

pub(super) struct Page<'a>
{
    pub(super) items: &'a [Value],
    identity: String,
    offset: usize,
    total: usize,
}

#[derive(Clone, Copy)]
pub(super) struct Published<'a>
{
    pub(super) job: &'a Job,
    pub(super) operation: &'a Value,
    timestamp: i64,
    ordinal: usize,
}

impl Project
{
    /// @brief 실제 저장한 개정과 원래 스냅샷을 별도 선택 대상으로 페이지화한다.
    pub fn result_revisions(&self, input: &Value) -> Result<Value>
    {
        let path = self.api_path()?;
        let mut anchors: Vec<_> = self.state.revisions.values().map(|revision|
            json!({"revision_id":revision.id,"snapshot_id":null,
                "reference":{"uri":format!("{path}/revisions/{}/project.json",revision.id),"bytes":revision.bytes,"sha256":revision.sha256}}))
            .collect();
        let mut anchors_by_id = crate::archive::original_snapshots(&self.root)?;
        for snapshot in self.snapshots()
        {
            let id: Uuid = serde_json::from_value(snapshot["snapshot_id"].clone())?;
            if anchors_by_id.insert(id,snapshot.clone()).is_some()
            {
                return Err(Error::Integrity("보존 스냅샷 식별자가 중복되었습니다."));
            }
        }
        for (id,snapshot) in anchors_by_id
        {
            let reference = if let Some(relative) = snapshot["artifact"]["uri"].as_str().filter(|uri| !uri.starts_with("projects/"))
            {
                json!({"uri":format!("{path}/{relative}"),"bytes":snapshot["artifact"]["bytes"],"sha256":snapshot["artifact"]["sha256"]})
            }
            else
            {
                snapshot["artifact"].clone()
            };
            anchors.push(json!({"revision_id":snapshot["revision_id"],"snapshot_id":id,"reference":reference}));
        }
        let page = Page::select(&anchors,input)?;
        let mut items = Vec::with_capacity(page.items.len());
        for (index,anchor) in page.items.iter().enumerate()
        {
            let revision = serde_json::from_value(anchor["revision_id"].clone())?;
            let snapshot = serde_json::from_value(anchor["snapshot_id"].clone())?;
            let (source,saved) = self.catalog_revision(revision,snapshot)?;
            let label = source["metadata"]["name"].as_str().ok_or(Error::Integrity("보존 개정의 이름이 없습니다."))?;
            let details = if let Some(snapshot) = &saved {&snapshot["description"]} else {&source["metadata"]["description"]};
            items.push(json!({"revision_id":revision,"snapshot_id":snapshot,"revision_hash":canonical_hash(&source)?,
                "name":label,"revision_label":format!("{label} (보존 개정 {})",page.offset+index+1),"description":details,
                "modified_at":source["metadata"]["modified_at"],"sealed_at":saved.as_ref().map(|snapshot| &snapshot["sealed_at"]),
                "is_current":revision == self.head(),"has_network_library":!network_entries(&source).is_empty()}));
        }
        page.finish(items,json!({"profile":"rfad.result-revisions/0.1","project_id":self.id()}))
    }

    /// @brief 선택한 저장 개정의 자료와 실제 게시된 독립 실행을 원본 선택자로 열거한다.
    pub fn result_sources(&self, input: &Value) -> Result<Value>
    {
        let kind = input["kind"].as_str().ok_or(Error::Schema("조회할 결과 목록 종류가 필요합니다."))?;
        let current = self.head();
        let current_document = self.read_revision(current)?;
        let revision: Option<Uuid> = serde_json::from_value(input["revision_id"].clone())?;
        let snapshot: Option<Uuid> = serde_json::from_value(input["snapshot_id"].clone())?;
        let selection = match kind
        {
            "network" if input["study_id"].is_null() && (revision.is_some() || snapshot.is_none()) =>
            {
                Some(revision.unwrap_or(current))
            }
            "all" if revision.is_none() && snapshot.is_none() && input["study_id"].is_null() => Some(current),
            "solver" if revision.is_none() && snapshot.is_none() && input["study_id"].is_null() => None,
            "sweep" if revision.is_none() && snapshot.is_none() && !input["study_id"].is_null() => None,
            "network" | "all" | "solver" | "sweep" => return Err(Error::Schema("결과 종류에 맞는 개정·스냅샷 선택이 필요합니다.")),
            _ => return Err(Error::Unsupported("지원하지 않는 결과 목록 종류입니다.")),
        };
        let mut network = Vec::new();
        if let Some(revision) = selection
        {
            let (document,_) = self.catalog_revision(revision,snapshot)?;
            for item in network_entries(&document)
            {
                let has_dataset = item["dataset"].is_object()
                    && (item["kind"] != "solver" || super::network_import::is_native_projection(item));
                network.push(json!({"source":{"kind":"network","dataset_id":item["id"],"revision_id":revision,"snapshot_id":snapshot},
                    "label":item["name"],"source_kind":item["kind"],"source_revision_id":revision,
                    "source_time":null,"result_state":"recorded","has_dataset":has_dataset,"reference":item["dataset"]}));
            }
        }
        let runs = self.published_results()?;
        let mut anchors = match kind
        {
            "all" => runs.iter().rev().filter(|run| run.operation["snapshot"]["revision_id"] == json!(current))
                .map(Published::catalog_row).collect::<Vec<_>>(),
            "solver" => runs.iter().map(Published::catalog_row).collect(),
            "sweep" => self.sweep_catalog_rows(serde_json::from_value(input["study_id"].clone())?)?,
            _ => Vec::new(),
        };
        if kind == "all"
        {
            network.reverse();
        }
        anchors.extend(network);
        let page = Page::select(&anchors,input)?;
        let mut items = page.items.to_vec();
        for item in &mut items
        {
            item.as_object_mut().ok_or(Error::Integrity("결과 목록 행의 형식이 다릅니다."))?.remove("reference");
            item["available_views"] = json!({"network":item["has_dataset"]});
        }
        let current_runs = runs.iter().filter(|run| run.operation["snapshot"]["revision_id"] == json!(current)).count();
        page.finish(items,json!({"profile":"rfad.result-source-list/0.1","project_id":self.id(),"resolved_revision_id":selection,
            "current_totals":{"network":network_entries(&current_document).len(),"solver":current_runs}}))
    }

    pub(super) fn result_solver_label(&self, id: Uuid) -> Result<(Value,usize)>
    {
        let published = self.published_results()?.into_iter().find(|entry| entry.job.run_id == id)
            .ok_or(Error::MissingArtifact("목록에 등록된 완료한 해석을 찾을 수 없습니다."))?;
        Ok((json!(published.label()),published.ordinal))
    }

    fn catalog_revision(&self, revision: Uuid, snapshot: Option<Uuid>) -> Result<(Value,Option<Value>)>
    {
        if let Some(id) = snapshot
        {
            let saved = self.registered_snapshot(id)?.ok_or(Error::MissingArtifact("보존 스냅샷을 찾을 수 없습니다."))?;
            if saved["revision_id"] != json!(revision)
            {
                return Err(Error::Conflict("선택한 스냅샷의 개정과 결과 목록의 개정이 다릅니다."));
            }
            Ok((self.frozen_source(&saved)?,Some(saved)))
        }
        else
        {
            Ok((self.read_revision(revision)?,None))
        }
    }

    pub(super) fn published_results(&self) -> Result<Vec<Published<'_>>>
    {
        let mut rows = Vec::new();
        for job in self.state.jobs.values().filter(|job| job.state() == "completed" && matches!(job.operation,Operation::SolverRun {..}))
        {
            let event = job.events.last().ok_or(Error::Integrity("해석 목록에 완료 이벤트가 없습니다."))?;
            let operation = &event["operation_result"];
            let timestamp = event["timestamp"].as_i64().ok_or(Error::Integrity("완료 해석의 원래 시각이 없습니다."))?;
            if operation["artifact_id"] != json!(job.run_id) || operation["snapshot"]["project_id"] != json!(self.id())
                || !operation["normalized_result"].is_object()
            {
                return Err(Error::Integrity("완료 해석의 소유 프로젝트 또는 정규 자료가 다릅니다."));
            }
            rows.push(Published {job,operation,timestamp,ordinal:0});
        }
        rows.sort_by_key(|entry| (entry.timestamp,entry.job.run_id));
        for (index,entry) in rows.iter_mut().enumerate()
        {
            entry.ordinal = index+1;
        }
        Ok(rows)
    }
}

impl Published<'_>
{
    pub(super) fn label(&self) -> String
    {
        self.label_with(&format!("해석 결과 {}",self.ordinal))
    }

    pub(super) fn label_with(&self, prefix: &str) -> String
    {
        let time = OffsetDateTime::from_unix_timestamp(self.timestamp).ok().and_then(|ts| ts.format(&Rfc3339).ok())
            .map_or_else(|| "기록 시각 표시 범위 초과".to_owned(), |value|
                format!("완료 {} UTC",value.trim_end_matches('Z')));
        let description = self.operation["snapshot"]["description"].as_str().filter(|text| !text.is_empty()).unwrap_or("설명 미지정");
        format!("{prefix}, {time}, {description}")
    }

    fn catalog_row(&self) -> Value
    {
        json!({"source":{"kind":"solver","artifact_id":self.job.run_id},"label":self.label(),"short_label":format!("해석 결과 {}",self.ordinal),
            "source_time":self.timestamp,"source_time_kind":"calculation_completed","source_kind":"solver",
            "source_revision_id":self.operation["snapshot"]["revision_id"],"result_state":"completed","has_dataset":true,
            "unavailable_reason":null,"reference":self.operation["normalized_result"]})
    }
}

impl<'a> Page<'a>
{
    pub(super) fn select(items: &'a [Value], input: &Value) -> Result<Self>
    {
        let number = |key| input[key].as_u64().and_then(|value| usize::try_from(value).ok());
        let offset = number("offset").filter(|value| *value == 0 || *value < items.len())
            .ok_or(Error::Resource("목록 시작 위치가 유효하지 않습니다."))?;
        let limit = number("limit").filter(|value| (1..=MAX_PAGE).contains(value))
            .ok_or(Error::Resource("결과 목록은 한 페이지에 1~25개까지 제공됩니다."))?;
        let identity = canonical_hash(&json!(items))?;
        if input["catalog_hash"].is_null()
        {
            if offset != 0
            {
                return Err(Error::Schema("후속 목록 페이지에는 첫 페이지의 목록 해시가 필요합니다."));
            }
        }
        else
        {
            let expected = input["catalog_hash"].as_str().filter(|value| crate::archive::valid_digest(value))
                .ok_or(Error::Schema("목록 고정 식별자는 정규 SHA-256이어야 합니다."))?;
            if expected != identity
            {
                return Err(Error::Conflict("결과 목록이 바뀌었습니다. 첫 페이지부터 다시 조회하십시오."));
            }
        }
        Ok(Self {items:&items[offset..(offset+limit).min(items.len())],identity,offset,total:items.len()})
    }

    pub(super) fn finish(self, items: Vec<Value>, mut result: Value) -> Result<Value>
    {
        let next = self.offset + items.len();
        result["items"] = json!(items);
        result["catalog_hash"] = json!(self.identity);
        result["offset"] = json!(self.offset);
        result["total"] = json!(self.total);
        result["next_offset"] = json!((next < self.total).then_some(next));
        if canonical_bytes(&result)?.len() > MAX_RESPONSE
        {
            return Err(Error::Resource("결과 목록이 128 KiB를 초과했습니다."));
        }
        Ok(result)
    }
}

fn network_entries(document: &Value) -> &[Value]
{
    document["extensions"]["rfad.network-library"]["datasets"].as_array().map(Vec::as_slice).unwrap_or(&[])
}
