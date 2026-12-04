//! @brief 현재 또는 과거 개정에서 고정 측정 기록과 관련 자료를 선택할 수 있게 한다.

use super::measurement_form::form;
use super::measurement_history::{MEASUREMENT_PROFILE, RESPONSE_LIMIT, registry_entry, registry_rows};
use super::*;
use crate::archive::MeasurementPublications;

impl Project
{
    /// @brief 선택한 개정의 기록 목록을 읽기 전용 페이지로 반환한다.
    pub(crate) fn read_measurement_context(&self, revision: Option<Uuid>, input: &Value, now: i64) -> Result<Value>
    {
        let current = self.head();
        let revision = revision.unwrap_or(current);
        let offset = input["offset"].as_u64().and_then(|offset| usize::try_from(offset).ok())
            .ok_or(Error::Resource("조회 시작 순번 또는 페이지 크기가 유효하지 않습니다."))?;
        let limit = input["limit"].as_u64().filter(|limit| (1..=32).contains(limit))
            .ok_or(Error::Resource("조회 시작 순번 또는 페이지 크기가 유효하지 않습니다."))? as usize;
        let document = self.measurement_revision(revision)?;
        let records = registry_rows(&document, "records")?;
        if offset > records.len()
        {
            return Err(Error::Schema("측정 기록 목록의 시작 순번이 범위를 벗어났습니다."));
        }
        let end = (offset + limit).min(records.len());
        let published = crate::archive::original_measurement_publications(&self.root, self.id())?;
        let mut items = Vec::with_capacity(end - offset);
        for entry in &records[offset..end]
        {
            let (id, creation, reference) = published_entry(&published, entry, "records")?;
            let original = self.measurement_revision(creation)?;
            if registry_entry(&original, "records", id)? != Some(entry)
            {
                return Err(Error::Integrity("측정 기록의 실제 생성 개정에 같은 색인이 없습니다."));
            }
            let loaded = self.open_measurement_record(creation, entry)?;
            let latest = !records.iter().any(|candidate| candidate["previous_record_id"] == entry["id"]);
            items.push(json!({"record_ref":reference,"name":entry["name"],"previous_record_id":entry["previous_record_id"],
                "is_latest":latest,"data_class":loaded.record()["data_class"],"summary":loaded.summary()?}));
        }
        let attachments = self.archived_measurement_attachments(&published, None)?.into_values().collect::<Vec<_>>();
        if attachments.len() > 16
        {
            return Err(Error::Resource("측정 첨부의 프로젝트별 목록 상한을 초과했습니다."));
        }
        let result = json!({"profile":MEASUREMENT_PROFILE,"project_id":self.id(),"revision_id":revision,"current_revision_id":current,
            "items":items,"offset":offset,"total":records.len(),"next_offset":(end < records.len()).then_some(end),
            "alignments":published_list(&published, &document, "alignments")?,
            "comparisons":published_list(&published, &document, "comparisons")?,
            "attachments":attachments,"snapshots":self.measurement_snapshots()?,"form":form(&Value::Null,now)?,
            "limits":{"records_per_kind":32,"record_bytes":64 * 1024,"registry_bytes":64 * 1024,"samples":1001,"page_size":201,
                "attachment_bytes":512 * 1024,"attachments_per_project":16,"attachment_total_bytes":8 * 1024 * 1024},
            "capabilities":{"record":false,"import_record":false,"align":[],"compare_record":false,
                "advanced_deembedding":false,"uncertainty_propagation":false},
            "physical_acceptance":"not_established"});
        if canonical_bytes(&result)?.len() > RESPONSE_LIMIT
        {
            return Err(Error::Resource("측정 응답이 256 KiB를 초과했습니다. 작은 페이지로 조회하십시오."));
        }
        Ok(result)
    }

    fn measurement_snapshots(&self) -> Result<Vec<Value>>
    {
        let mut snapshots = crate::archive::original_snapshots(&self.root)?;
        for snapshot in self.snapshots()
        {
            let id: Uuid = serde_json::from_value(snapshot["snapshot_id"].clone())?;
            if snapshots.insert(id, snapshot.clone()).is_some()
            {
                return Err(Error::Integrity("보존 스냅샷의 등록 식별자가 중복되었습니다."));
            }
        }
        Ok(snapshots.into_iter().filter(|(_, snapshot)| snapshot["project_id"] == json!(self.id()))
            .map(|(id, snapshot)| json!({"id":id,"revision_id":snapshot["revision_id"],"content_hash":snapshot["content_hash"],
                "description":snapshot["description"].as_str().unwrap_or_default()})).collect())
    }
}

fn published_entry(published: &MeasurementPublications, entry: &Value, collection: &str) -> Result<(Uuid, Uuid, Value)>
{
    let id: Uuid = serde_json::from_value(entry["id"].clone())?;
    let (revision, _, _) = published.get(&id).filter(|(_, artifact, kind)| *kind == collection && *artifact == entry["artifact"])
        .ok_or(Error::MissingArtifact("측정 기록의 원래 게시 명령을 찾을 수 없습니다."))?;
    Ok((id, *revision, json!({"id":id,"sha256":entry["artifact"]["sha256"],"revision_id":revision})))
}

fn published_list(published: &MeasurementPublications, document: &Value, collection: &str) -> Result<Vec<Value>>
{
    registry_rows(document, collection)?.iter().map(|entry| {
        let (_, _, reference) = published_entry(published, entry, collection)?;
        Ok(json!({"name":entry["name"],"record_ref":reference}))
    }).collect()
}
