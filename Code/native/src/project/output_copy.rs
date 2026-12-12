//! @brief 소유한 제조 출력의 등록 전체 파일을 원자 저장 가능한 검증 ZIP으로 준비한다.

mod verification;

#[cfg(test)]
mod tests;

use super::*;
use crate::archive::{normalize_zip_version, verify_stored_members};
use std::io::Cursor;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const MAX_FILES: usize = 43;
const MAX_FILE_BYTES: u64 = 16*1024*1024;
const MAX_PACKAGE_BYTES: u64 = 64*1024*1024;
const MAX_CONTAINER_BYTES: usize = MAX_PACKAGE_BYTES as usize+32*1024;

struct Member
{
    name: String,
    bytes: u64,
    digest: String,
    raw: Vec<u8>,
}

impl Project
{
    /// @brief 검수한 원래 제조 발행에서 전체 파일의 실제 SHA-256을 대조해 ZIP을 구성한다.
    pub fn desktop_pcb_copy(&self, job: Uuid, manifest_hash: &str) -> Result<PreparedPackageCopy>
    {
        if !crate::archive::valid_digest(manifest_hash) || self.kicad_output_format(job).is_none() && !self.is_cam_output(job)
        {
            return Err(Error::Conflict("검증 사본으로 저장할 보존 제조 발행을 선택하십시오."));
        }
        let item = self.export_get(job)?;
        let result = &item["result"];
        let manifest = &item["manifest"];
        if item["state"] != "completed" || item["manifest_sha256"] != manifest_hash
            || item["operation_method"] != "export.build"
            || manifest["schema"] != "rfad.exchange-package/0.1" || manifest["source_snapshot"] != result["snapshot"]
            || result["snapshot"]["project_id"] != json!(self.id()) || manifest["profile"] != item["profile"] || manifest["format"] != item["format"]
        {
            return Err(Error::Integrity("검증 사본의 제조 발행과 원래 매니페스트의 결합이 다릅니다."));
        }
        verification::check(&item)?;
        if self.is_cam_output(job)
        {
            self.check_cam_reception(job, manifest_hash)?;
        }
        else
        {
            self.check_kicad_reception(job, manifest_hash)?;
        }
        let artifacts = result["artifacts"].as_array().filter(|rows| (2..=MAX_FILES).contains(&rows.len()))
            .ok_or(Error::Integrity("보존한 제조 발행의 실제 전체 파일 목록이 필요합니다."))?;
        let records = manifest["files"].as_array().filter(|rows| rows.len()+1 == artifacts.len())
            .ok_or(Error::Integrity("제조 매니페스트의 파일 수가 원래 발행과 다릅니다."))?;
        let run: Uuid = serde_json::from_value(manifest["run_id"].clone())?;
        let folder = format!("{}/artifacts/{run}",self.api_path()?);
        let names = records.iter().map(|row| row["path"].as_str().ok_or(Error::Integrity("제조 매니페스트에 파일 이름이 없습니다.")))
            .chain(std::iter::once(Ok("manifest.json")));
        let mut total = 0;
        let mut seen = BTreeSet::new();
        let mut members = Vec::with_capacity(artifacts.len());
        for (filename, expected) in names.zip(records.iter().map(Some).chain(std::iter::once(None)))
        {
            let name = filename?;
            crate::archive::validate_path(name)?;
            if name.contains('/') || name.contains('\\') || name.len() > 120 || !seen.insert(name.to_ascii_lowercase())
            {
                return Err(Error::Integrity("제조 사본의 파일명은 중복 없는 단일 상대 이름이어야 합니다."));
            }
            let path = format!("{folder}/{name}");
            let mut matches = artifacts.iter().filter(|row| row["uri"] == path);
            let reference = matches.next().ok_or(Error::Integrity("원래 제조 파일이 이 발행에 등록되지 않았습니다."))?;
            if matches.next().is_some() || reference["run_id"] != manifest["run_id"]
                || reference["snapshot_id"] != result["snapshot"]["snapshot_id"]
                || reference["profile_id"] != item["profile"]
            {
                return Err(Error::Integrity("제조 사본 파일의 등록된 작업, 형식 또는 스냅샷이 다릅니다."));
            }
            if let Some(expected) = expected
            {
                for key in ["sha256","bytes","role","media_type"]
                {
                    if reference[key] != expected[key]
                    {
                        return Err(Error::Integrity("제조 파일의 매니페스트 기록과 등록 참조가 다릅니다."));
                    }
                }
            }
            else if reference["role"] != "manifest" || reference["sha256"] != manifest_hash
            {
                return Err(Error::Integrity("제조 사본의 원래 매니페스트 식별자가 다릅니다."));
            }
            let bytes = reference["bytes"].as_u64().filter(|value| (1..=MAX_FILE_BYTES).contains(value))
                .ok_or(Error::Resource("제조 사본 개별 파일 바이트가 상한을 초과했습니다."))?;
            total += bytes;
            if total > MAX_PACKAGE_BYTES
            {
                return Err(Error::Resource("제조 사본 파일의 합계는 64 MiB까지 지원합니다."));
            }
            let digest = reference["sha256"].as_str().ok_or(Error::Integrity("제조 원래 파일에 정규 SHA-256이 필요합니다."))?;
            let raw = self.read_artifact_reference(reference,MAX_FILE_BYTES)?;
            members.push(Member {name:name.to_owned(),bytes,digest:digest.to_owned(),raw});
        }
        let raw = verified_zip(members)?;
        let stem = match item["format"].as_str()
        {
            Some(BOARD_FORMAT) => "KiCad-board",
            Some(FOOTPRINT_FORMAT) => "KiCad-footprint",
            Some(CAM_FORMAT) => "CAM",
            _ => return Err(Error::Integrity("제조 사본의 저장 확장자가 유효하지 않습니다.")),
        };
        let name = format!("TraceWave-{stem}-{}.zip",&manifest_hash[..12]);
        Ok(PreparedPackageCopy::new(name,raw,self.protected_workspace().to_owned()))
    }
}

/// @brief Job이 참조한 상대 파일명을 원래 이름 그대로 ZIP 최상위에 기록한다.
fn verified_zip(members: Vec<Member>) -> Result<Vec<u8>>
{
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let entry = SimpleFileOptions::default().compression_method(CompressionMethod::Stored).unix_permissions(0o644);
    for member in &members
    {
        writer.start_file(&member.name,entry).map_err(|_| Error::Integrity("제조 ZIP의 원래 파일명을 작성할 수 없습니다."))?;
        writer.write_all(&member.raw)?;
    }
    let mut raw = writer.finish().map_err(|_| Error::Integrity("제조 ZIP의 중앙 목록을 작성할 수 없습니다."))?.into_inner();
    if raw.len() > MAX_CONTAINER_BYTES
    {
        return Err(Error::Resource("제조 전달 ZIP의 최종 바이트가 상한을 초과했습니다."));
    }
    normalize_zip_version(&mut raw)?;
    verify_stored_members(&raw,members.iter().map(|member| (member.name.as_str(),member.bytes,member.digest.as_str())))?;
    Ok(raw)
}
