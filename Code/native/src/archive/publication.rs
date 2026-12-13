//! @brief 공개 발행의 봉인 파일, 고정 식별자 및 범위 조회를 관리한다.

use super::{Error, MAX_ZIP, PROFILE, PathBuf, Project, Reference, Result, Value, export, fs, json, validate_path};
use crate::canonical::sha256;
use crate::project::HANDOFF_PROFILE;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{ErrorKind, Read};
use uuid::Uuid;

pub(crate) const ARCHIVE_EXPORT_PROFILE: &str = PROFILE;
pub(crate) const ARCHIVE_CHUNK_BYTES: u64 = 128 * 1024;
pub(crate) const MAX_PUBLICATIONS: usize = 32;

/// @brief 공개 발행에 고정할 개정, 포함 범위, 검토 및 요청 키다.
pub(crate) struct ArchiveBuildRequest<'a>
{
    pub epoch: Uuid,
    pub key: &'a str,
    pub digest: String,
    pub expected: Uuid,
    pub include_sources: bool,
    pub review_hash: &'a str,
}

/// @brief 발행 뒤에도 다시 읽을 수 있는 원래 공개 응답이다.
#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Publication
{
    pub profile: String,
    project_id: Uuid,
    pub package_id: Uuid,
    revision_id: Uuid,
    #[serde(default,skip_serializing_if = "Option::is_none")]
    snapshot_id: Option<Uuid>,
    artifact: Reference,
    review_hash: String,
    file_name: String,
    chunk_bytes: u64,
}

impl Publication
{
    pub fn build(project: &Project, request: &ArchiveBuildRequest<'_>, stored: &BTreeMap<Uuid, Self>)
        -> Result<Self>
    {
        let prepared = export::check_review(project, request.include_sources, request.review_hash)?;
        let identity = Uuid::new_v5(&project.id(), format!("archive:{}", request.review_hash).as_bytes());
        if let Some(existing) = stored.get(&identity)
        {
            existing.verified_range(project, 0, 0)?;
            return Ok(existing.clone());
        }
        if stored.len() >= MAX_PUBLICATIONS
        {
            return Err(Error::Resource("보존 ZIP 발행 목록이 32개에 도달했습니다."));
        }
        let encoded = export::encode(prepared)?;
        let file = format!("{identity}.rfad.zip");
        let publication = Self {
            profile:PROFILE.to_owned(), project_id:project.id(), package_id:identity, revision_id:request.expected,
            snapshot_id:None,
            artifact:Reference {uri:format!("{}/handoff/{file}", project.api_path()?),
                bytes:encoded.raw.len() as u64, sha256:encoded.sha256},
            review_hash:request.review_hash.to_owned(),
            file_name:format!("TraceWave-복원-{}.rfad.zip", &request.expected.to_string()[..8]),
            chunk_bytes:ARCHIVE_CHUNK_BYTES,
        };
        let output = publication.file_path(project, true)?;
        export::publish_file(&output, &encoded.raw, true)?;
        Ok(publication)
    }

    /// @brief 조회 전용 묶음의 불변 식별자에 검증한 ZIP을 한 번 게시한다.
    pub(crate) fn publish_handoff(project: &Project, snapshot: &Value, review: &str, raw: &[u8]) -> Result<Self>
    {
        let identity = Self::handoff_id(project.id(),review);
        let revision_id: Uuid = serde_json::from_value(snapshot["revision_id"].clone())?;
        let publication = Self {
            profile:HANDOFF_PROFILE.to_owned(),project_id:project.id(),package_id:identity,revision_id,
            snapshot_id:Some(serde_json::from_value(snapshot["snapshot_id"].clone())?),
            artifact:Reference {uri:format!("{}/handoff/{identity}.rfad.zip",project.api_path()?),
                bytes:raw.len() as u64,sha256:sha256(raw)},review_hash:review.to_owned(),
            file_name:format!("TraceWave-{}.rfad.zip",&revision_id.to_string()[..8]),chunk_bytes:ARCHIVE_CHUNK_BYTES,
        };
        let output = publication.file_path(project,true)?;
        export::publish_file(&output,raw,true)?;
        Ok(publication)
    }

    pub(crate) fn handoff_id(project: Uuid, review: &str) -> Uuid
    {
        Uuid::new_v5(&project,format!("handoff:{review}").as_bytes())
    }

    pub fn read(&self, project: &Project, sha256: &str, offset: u64) -> Result<Value>
    {
        if sha256 != self.artifact.sha256
        {
            return Err(Error::Integrity("선택한 보존 ZIP의 고정 해시가 다릅니다."));
        }
        let total = self.artifact.bytes;
        if offset >= total || offset % ARCHIVE_CHUNK_BYTES != 0
        {
            return Err(Error::Resource("보존 ZIP의 실제 범위에 있는 청크 시작 위치가 필요합니다."));
        }
        let end = (offset + ARCHIVE_CHUNK_BYTES).min(total);
        let raw = self.verified_range(project, offset, end)?;
        Ok(json!({
            "profile":self.profile,"project_id":project.id(),"package_id":self.package_id,
            "sha256":sha256,"total":total,"offset":offset,"next_offset":(end < total).then_some(end),
            "content_base64":STANDARD.encode(raw),
        }))
    }

    pub(crate) fn prepare_copy(&self, project: &Project, sha256: &str) -> Result<(String,Vec<u8>)>
    {
        if sha256 != self.artifact.sha256
        {
            return Err(Error::Integrity("전달할 ZIP의 고정 해시가 다릅니다."));
        }
        let raw = self.verified_range(project,0,self.artifact.bytes)?;
        Ok((self.file_name.clone(),raw))
    }

    fn file_path(&self, project: &Project, create: bool) -> Result<PathBuf>
    {
        self.owned_path(&project.root, project.id(), create)
    }

    /// @brief 기록자와 읽기 전용 복구가 같은 소유 프로젝트와 실제 발행 폴더를 대조한다.
    fn owned_path(&self, root: &std::path::Path, project: Uuid, create: bool) -> Result<PathBuf>
    {
        let folder = root.join("publications");
        if create
        {
            match fs::create_dir(&folder)
            {
                Ok(()) => (),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
                Err(error) => return Err(error.into()),
            }
        }
        validate_path(&self.artifact.uri)?;
        if folder.canonicalize()? != folder || !folder.is_dir()
            || self.project_id != project || !matches!(self.profile.as_str(),PROFILE | HANDOFF_PROFILE)
            || (self.snapshot_id.is_some() != (self.profile == HANDOFF_PROFILE))
            || !self.artifact.uri.starts_with("projects/")
            || !self.artifact.uri.ends_with(&format!("/handoff/{}.rfad.zip", self.package_id))
        {
            return Err(Error::Integrity("발행 파일의 원래 소유 경로가 다릅니다."));
        }
        Ok(folder.join(format!("{}.rfad.zip", self.package_id)))
    }

    /// @brief 같은 읽기 스트림에서 전체 봉인과 요청 바이트를 함께 확인한다.
    pub(crate) fn verified_range(&self, project: &Project, start: u64, end: u64) -> Result<Vec<u8>>
    {
        let path = self.file_path(project, false)?;
        self.read_verified(path, start, end)
    }

    /// @brief 복구 조회는 기록자 잠금이나 디렉터리 생성 없이 발행 ID와 전체 ZIP 해시를 대조한다.
    pub(crate) fn verify_recovery(&self, root: &std::path::Path, project: Uuid) -> Result<Uuid>
    {
        let expected = if self.profile == HANDOFF_PROFILE
        {
            Self::handoff_id(project, &self.review_hash)
        }
        else
        {
            Uuid::new_v5(&project, format!("archive:{}", self.review_hash).as_bytes())
        };
        if expected != self.package_id
        {
            return Err(Error::Integrity("발행 ID와 검토 해시가 일치하지 않습니다."));
        }
        self.read_verified(self.owned_path(&root.canonicalize()?, project, false)?, 0, 0)?;
        Ok(self.revision_id)
    }

    /// @brief 요청 범위와 무관하게 파일 끝까지 읽어 당초 바이트 수와 해시를 확인한다.
    fn read_verified(&self, path: PathBuf, start: u64, end: u64) -> Result<Vec<u8>>
    {
        if !fs::symlink_metadata(&path)?.file_type().is_file()
            || !(1..=MAX_ZIP).contains(&self.artifact.bytes)
        {
            return Err(Error::Integrity("발행 기록이 가리키는 봉인 파일이 올바르지 않습니다."));
        }
        let mut file = fs::File::open(path)?;
        let mut digest = Sha256::new();
        let mut position = 0;
        let mut chunk = vec![0; (end - start) as usize];
        let mut buffer = [0; 32 * 1024];
        loop
        {
            let size = file.read(&mut buffer)?;
            if size == 0
            {
                break;
            }
            let next = position + size as u64;
            if next > self.artifact.bytes
            {
                return Err(Error::Integrity("발행 파일의 크기가 봉인 기록과 다릅니다."));
            }
            digest.update(&buffer[..size]);
            let first = start.max(position);
            let last = end.min(next);
            if first < last
            {
                chunk[(first - start) as usize..(last - start) as usize]
                    .copy_from_slice(&buffer[(first - position) as usize..(last - position) as usize]);
            }
            position = next;
        }
        if position != self.artifact.bytes || format!("{:x}", digest.finalize()) != self.artifact.sha256
        {
            return Err(Error::Integrity("발행 파일의 크기 또는 해시가 봉인 기록과 다릅니다."));
        }
        Ok(chunk)
    }
}
