//! @brief 연구와 검증·인계 보고서의 봉인 원본을 읽는다.

use super::*;
use crate::canonical::sha256;
use std::io::{Cursor,Read};

const MAX_HANDOFF: u64 = 8 * 1024 * 1024;
const MAX_MANIFEST: u64 = 256 * 1024;

impl<'a> Activity<'a>
{
    /// @brief 존재하는 보고서만 원래 스냅샷과 함께 결과 검색에 표시한다.
    pub(super) fn report_entries(&self, includes: &impl Fn(Kind,Uuid) -> bool, entries: &mut Vec<Entry<'a>>) -> Result<()>
    {
        for study in self.project.state.studies.values()
        {
            if study.assessment.is_some() && includes(Kind::Study,study.id)
            {
                entries.push(Entry::recorded(Kind::Study,study.id,&json!(study.name),&json!(study.state),&study.snapshot,
                    &json!(study.created_at),Record::Study(study)));
            }
        }
        for campaign in self.project.state.rf_validations.values()
        {
            for report in &campaign.reports
            {
                let id = identity(&report["report_id"])?;
                if includes(Kind::Rf,id)
                {
                    entries.push(Entry::recorded(Kind::Rf,id,&json!(campaign.name),&report["status"],&campaign.snapshot,
                        &report["created_at"],Record::Rf(campaign.id,report)));
                }
            }
        }
        for package in self.project.state.publications.values().filter(|package| package.profile == super::super::HANDOFF_PROFILE)
        {
            if !includes(Kind::Handoff,package.package_id)
            {
                continue;
            }
            let record = serde_json::to_value(package)?;
            let snapshot = self.project.registered_snapshot(identity(&record["snapshot_id"])?)?
                .ok_or(Error::Integrity("인계 보고서의 등록 스냅샷을 찾을 수 없습니다."))?;
            if record["project_id"] != json!(self.project.id()) || snapshot["revision_id"] != record["revision_id"]
            {
                return Err(Error::Integrity("인계 보고서의 소유 또는 고정 개정이 다릅니다."));
            }
            let description = snapshot["description"].as_str().filter(|label| !label.is_empty())
                .or_else(|| record["file_name"].as_str()).unwrap_or_default();
            entries.push(Entry::recorded(Kind::Handoff,package.package_id,&json!(format!("인계 보고서: {description}")),
                &json!("recorded"),&snapshot,&Value::Null,Record::Handoff(package)));
        }
        Ok(())
    }

    pub(super) fn rf_detail(&self, id: Uuid, campaign: Uuid, report: &Value, snapshot: &Value) -> Result<Value>
    {
        let body = super::super::rf_validation::verified_json(self.project,&report["artifact"])?;
        if body["report_id"] != json!(id) || body["validation_id"] != json!(campaign)
            || body["snapshot"] != *snapshot || report["assessment_hash"] != json!(canonical_hash(&body)?)
        {
            return Err(Error::Integrity("RF 보고서가 등록한 원래 개정이나 해시와 다릅니다."));
        }
        Ok(body)
    }

    /// @brief 게시한 ZIP의 보고서와 전체 파일 목록을 원래 내용 해시로 확인한다.
    pub(super) fn handoff_detail(&self, package: &Publication, snapshot: &Value) -> Result<Value>
    {
        let record = serde_json::to_value(package)?;
        let artifact = &record["artifact"];
        if artifact["bytes"].as_u64().is_none_or(|bytes| bytes == 0 || bytes > MAX_HANDOFF)
        {
            return Err(Error::Resource("인계 보고서 ZIP이 읽기 상한을 초과합니다."));
        }
        let digest = artifact["sha256"].as_str().ok_or(Error::Integrity("인계 보고서의 게시 해시가 없습니다."))?;
        let (_,raw) = package.prepare_copy(self.project,digest)?;
        let mut bundle = zip::ZipArchive::new(Cursor::new(&raw))
            .map_err(|_| Error::Integrity("인계 ZIP의 구조가 올바르지 않습니다."))?;
        let manifest_raw = member(&mut bundle,"manifest.json",MAX_MANIFEST)?;
        let manifest: Value = serde_json::from_slice(&manifest_raw)?;
        if manifest["schema"] != super::super::HANDOFF_PROFILE
            || canonical_bytes(&manifest)? != manifest_raw
            || ["snapshot_id","revision_id","project_id","content_hash"].into_iter().any(|key| manifest[key] != snapshot[key])
        {
            return Err(Error::Integrity("인계 매니페스트와 등록 개정이 다릅니다."));
        }
        let published = rows(&manifest["files"]);
        let digest = sha256(&manifest_raw);
        let mut files = vec![("manifest.json",manifest_raw.len() as u64,digest.as_str())];
        for row in published
        {
            let uri = row["uri"].as_str().ok_or(Error::Integrity("인계 원본 파일의 경로가 없습니다."))?;
            let bytes = row["bytes"].as_u64().ok_or(Error::Integrity("인계 원본 파일의 길이가 없습니다."))?;
            let digest = row["sha256"].as_str().ok_or(Error::Integrity("인계 원본 파일의 해시가 없습니다."))?;
            files.push((uri,bytes,digest));
        }
        crate::archive::verify_stored_members(&raw,files.into_iter())?;
        let report_raw = member(&mut bundle,"report.json",MAX_RESPONSE as u64)?;
        let report: Value = serde_json::from_slice(&report_raw)?;
        if canonical_bytes(&report)? != report_raw || report["snapshot_id"] != snapshot["snapshot_id"]
            || report["revision_id"] != snapshot["revision_id"] || report["content_hash"] != snapshot["content_hash"]
        {
            return Err(Error::Integrity("인계 보고서의 원래 개정이나 해시가 다릅니다."));
        }
        Ok(report)
    }
}

fn member(bundle: &mut zip::ZipArchive<Cursor<&Vec<u8>>>, name: &str, limit: u64) -> Result<Vec<u8>>
{
    let entry = bundle.by_name(name).map_err(|_| Error::Integrity("ZIP에 등록한 보고서 원본이 없습니다."))?;
    if entry.size() > limit
    {
        return Err(Error::Resource("ZIP의 보고서가 읽기 상한을 초과합니다."));
    }
    let mut bytes = Vec::with_capacity(entry.size() as usize);
    entry.take(limit+1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit
    {
        return Err(Error::Resource("ZIP의 보고서가 읽기 상한을 초과합니다."));
    }
    Ok(bytes)
}
