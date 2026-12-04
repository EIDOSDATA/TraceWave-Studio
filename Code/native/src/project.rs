//! @brief 프로젝트 단일 기록자와 불변 개정 파일을 관리한다.

use crate::canonical::{canonical_bytes, canonical_hash, sha256};
use crate::translate::{MoveReceipt, MoveRequest, translate};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

const MAX_DOCUMENT_BYTES: u64 = 24 * 1024 * 1024;
const STATE_FILE: &str = "state.json";
const STATE_VERSION: &str = "tracewave.native-project/0.1";

/// @brief 저장한 원본의 식별자, 파일 해시와 바이트 수다.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Revision
{
    pub id: Uuid,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Clone, Deserialize, Serialize)]
struct ReceiptRecord
{
    request_hash: String,
    command_id: Uuid,
    receipt: MoveReceipt,
}

#[derive(Clone, Deserialize, Serialize)]
struct State
{
    version: String,
    project_id: Uuid,
    head: Uuid,
    saved: Uuid,
    revisions: BTreeMap<Uuid, Revision>,
    #[serde(default)]
    receipts: BTreeMap<Uuid, ReceiptRecord>,
}

/// @brief 폴더의 잠금을 보유하는 동안 프로젝트를 편집할 수 있다.
pub struct Project
{
    root: PathBuf,
    state: State,
    _lock: File,
}

impl Project
{
    /// @brief 제공한 설계 원본을 새 경로의 최초 저장 개정으로 기록한다.
    pub fn create(path: &Path, document: &Value) -> Result<Self>
    {
        let (project_id, revision_id) = document_ids(document)?;
        let (revision, raw) = encode_revision(revision_id, document)?;
        match fs::create_dir(path)
        {
            Ok(()) => (),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists =>
            {
                return Err(Error::Conflict("프로젝트 경로가 이미 존재합니다."));
            }
            Err(error) => return Err(error.into()),
        }
        let root = path.canonicalize()?;
        let lock = lock(&root)?;
        let state = State {
            version: STATE_VERSION.to_owned(),
            project_id,
            head: revision_id,
            saved: revision_id,
            revisions: BTreeMap::from([(revision_id, revision)]),
            receipts: BTreeMap::new(),
        };
        write_revision(&root, revision_id, &raw)?;
        write_state(&root, &state)?;
        Ok(Self {
            root,
            state,
            _lock: lock,
        })
    }

    /// @brief 단일 기록자 잠금을 얻고 현재 개정과 저장 개정의 무결성을 확인한다.
    pub fn open(path: &Path) -> Result<Self>
    {
        let root = path.canonicalize()?;
        let lock = lock(&root)?;
        let state: State = serde_json::from_slice(&read_bounded(&root.join(STATE_FILE))?)?;
        if state.version != STATE_VERSION
        {
            return Err(Error::Version("지원하지 않는 네이티브 저장 형식입니다."));
        }
        let project = Self {
            root,
            state,
            _lock: lock,
        };
        project.read_revision(project.head())?;
        if project.head() != project.saved_revision()
        {
            project.read_revision(project.saved_revision())?;
        }
        Ok(project)
    }

    /// @brief 프로젝트 원본의 ID를 반환한다.
    pub fn id(&self) -> Uuid
    {
        self.state.project_id
    }

    /// @brief 마지막으로 접수한 편집의 개정을 반환한다.
    pub fn head(&self) -> Uuid
    {
        self.state.head
    }

    /// @brief 마지막으로 저장한 개정을 반환한다.
    pub fn saved_revision(&self) -> Uuid
    {
        self.state.saved
    }

    /// @brief 이 프로젝트에 게시된 개정의 파일 참조를 반환한다.
    pub fn revision(&self, id: Uuid) -> Result<&Revision>
    {
        self.state
            .revisions
            .get(&id)
            .ok_or(Error::Schema("프로젝트에 등록되지 않은 개정입니다."))
    }

    /// @brief 이전 개정도 파일 해시와 식별자를 검증한 후 읽는다.
    pub fn read_revision(&self, id: Uuid) -> Result<Value>
    {
        let revision = self.revision(id)?;
        let raw = read_bounded(&revision_path(&self.root, id))?;
        if revision.id != id || revision.bytes != raw.len() as u64 || revision.sha256 != sha256(&raw)
        {
            return Err(Error::Integrity("개정 파일의 해시나 크기가 다릅니다."));
        }
        let document = serde_json::from_slice(&raw)?;
        if document_ids(&document)? != (self.id(), id) || canonical_bytes(&document)? != raw
        {
            return Err(Error::Integrity("개정 식별자나 정규 바이트가 다릅니다."));
        }
        Ok(document)
    }

    /// @brief 평행 이동을 적용하고 적용 결과와 영수증을 함께 게시한다.
    pub fn move_conductor(&mut self, request: &MoveRequest) -> Result<MoveReceipt>
    {
        request.offsets_m()?;
        let request_hash = canonical_hash(&serde_json::to_value(request)?)?;
        if let Some(record) = self.state.receipts.get(&request.request_key)
        {
            if record.request_hash != request_hash
            {
                return Err(Error::IdempotencyConflict("다른 이동 요청에 사용한 키입니다."));
            }
            return Ok(record.receipt.clone());
        }
        if request.expected_revision != self.head()
        {
            return Err(Error::Conflict("기준 개정이 현재 개정과 다릅니다."));
        }
        if self.state.receipts.values().any(|record| record.command_id == request.command_id)
        {
            return Err(Error::Conflict("이미 사용한 명령 ID입니다."));
        }
        if self.state.receipts.len() >= 2048
        {
            return Err(Error::Resource("명령 이력 상한에 도달했습니다."));
        }
        let mut document = self.read_revision(self.head())?;
        translate(&mut document, request)?;
        let id = Uuid::new_v4();
        let modified_at = document["metadata"]["modified_at"]
            .as_str()
            .and_then(|value| OffsetDateTime::parse(value, &Rfc3339).ok())
            .ok_or(Error::Schema("유효한 수정 시각이 필요합니다."))?;
        let timestamp = OffsetDateTime::now_utc().max(modified_at)
            .format(&Rfc3339)
            .map_err(|_| Error::Schema("수정 시각을 기록할 수 없습니다."))?;
        document["parent_revision_ids"] = serde_json::json!([self.head()]);
        document["revision_id"] = serde_json::json!(id);
        document["metadata"]["modified_at"] = Value::String(timestamp);
        let receipt = MoveReceipt {
            project_id: self.id(),
            new_revision: id,
            revision_hash: canonical_hash(&document)?,
            changed_ids: [request.geometry_id],
        };
        let (revision, raw) = encode_revision(id, &document)?;
        let mut state = self.state.clone();
        state.head = id;
        state.revisions.insert(id, revision);
        state.receipts.insert(request.request_key, ReceiptRecord {
            request_hash,
            command_id: request.command_id,
            receipt: receipt.clone(),
        });
        write_revision(&self.root, id, &raw)?;
        write_state(&self.root, &state)?;
        self.state = state;
        Ok(receipt)
    }

    /// @brief 현재 개정을 저장 기준점으로 게시하며 재저장에는 개정을 추가하지 않는다.
    pub fn save(&mut self, expected: Uuid) -> Result<&Revision>
    {
        if expected != self.head()
        {
            return Err(Error::Conflict("저장할 개정이 현재 개정과 다릅니다."));
        }
        self.read_revision(expected)?;
        if self.state.saved != expected
        {
            let mut state = self.state.clone();
            state.saved = expected;
            write_state(&self.root, &state)?;
            self.state = state;
        }
        self.revision(expected)
    }

    /// @brief 과거 개정의 봉인된 복소 결과 원본, 정규 데이터 또는 HDF5를 읽는다.
    pub fn read_network_artifact(&self, revision: Uuid, dataset: Uuid, kind: &str) -> Result<Vec<u8>>
    {
        if !matches!(kind, "raw" | "dataset" | "normalized_hdf5")
        {
            return Err(Error::Schema("지원하지 않는 복소 자료 파일 종류입니다."));
        }
        let document = self.read_revision(revision)?;
        let records = document["extensions"]["rfad.network-library"]["datasets"]
            .as_array()
            .ok_or(Error::Schema("이 개정에 복소 자료가 없습니다."))?;
        let id = dataset.to_string();
        let record = records.iter().find(|record| record["id"].as_str() == Some(&id))
            .ok_or(Error::Schema("이 개정에 등록되지 않은 복소 자료입니다."))?;
        self.read_artifact_reference(&record[kind], 8 * 1024 * 1024)
    }

    /// @brief 프로젝트 상대 참조의 바이트 수와 SHA-256을 검증한다.
    pub(crate) fn read_artifact_reference(&self, reference: &Value, limit: u64) -> Result<Vec<u8>>
    {
        let length = reference["bytes"].as_u64()
            .filter(|length| *length > 0 && *length <= limit)
            .ok_or(Error::Resource("산출물 참조의 크기가 상한을 벗어났습니다."))?;
        let uri = reference["uri"]
            .as_str()
            .ok_or(Error::Schema("산출물에 경로 참조가 필요합니다."))?;
        let relative = Path::new(uri);
        if !uri.starts_with("projects/")
            || uri.contains(['\\', ':'])
            || uri.split('/').any(|part| matches!(part, "" | "." | ".."))
            || !relative.components().all(|part| matches!(part, std::path::Component::Normal(_)))
        {
            return Err(Error::Schema("프로젝트 기준의 상대 경로가 필요합니다."));
        }
        let path = self.root.join(relative).canonicalize()?;
        if !path.starts_with(&self.root)
        {
            return Err(Error::Schema("산출물 경로가 프로젝트 밖을 가리킵니다."));
        }
        let raw = read_limited(&path, length)?;
        if reference["sha256"].as_str() != Some(&sha256(&raw)) || length != raw.len() as u64
        {
            return Err(Error::Integrity("산출물 파일의 해시나 크기가 다릅니다."));
        }
        Ok(raw)
    }
}

fn document_ids(document: &Value) -> Result<(Uuid, Uuid)>
{
    if document["schema_version"].as_str() != Some("rfad.project/0.6")
    {
        return Err(Error::Version("현재 편집 범위는 rfad.project/0.6입니다."));
    }
    Ok((
        serde_json::from_value(document["project_id"].clone())?,
        serde_json::from_value(document["revision_id"].clone())?,
    ))
}

fn lock(root: &Path) -> Result<File>
{
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(".write.lock"))?;
    match file.try_lock()
    {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(Error::Conflict("이미 연 프로젝트입니다.")),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

fn read_bounded(path: &Path) -> Result<Vec<u8>>
{
    read_limited(path, MAX_DOCUMENT_BYTES)
}

pub(crate) fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>>
{
    let mut raw = Vec::new();
    File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut raw)?;
    if raw.len() as u64 > limit
    {
        return Err(Error::Resource("파일을 읽는 최대 바이트 수를 초과했습니다."));
    }
    Ok(raw)
}

fn check_size(raw: &[u8]) -> Result<()>
{
    if raw.len() as u64 > MAX_DOCUMENT_BYTES
    {
        return Err(Error::Resource("프로젝트 저장 파일의 24 MiB 한도를 초과했습니다."));
    }
    Ok(())
}

fn encode_revision(id: Uuid, document: &Value) -> Result<(Revision, Vec<u8>)>
{
    let raw = canonical_bytes(document)?;
    check_size(&raw)?;
    let revision = Revision {
        id,
        sha256: sha256(&raw),
        bytes: raw.len() as u64,
    };
    Ok((revision, raw))
}

fn revision_path(root: &Path, id: Uuid) -> PathBuf
{
    root.join("revisions").join(id.to_string()).join("project.json")
}

fn write_revision(root: &Path, id: Uuid, raw: &[u8]) -> Result<()>
{
    let path = revision_path(root, id);
    let folder = path.parent().expect("개정 파일은 개정 폴더에 속합니다.");
    fs::create_dir_all(folder)?;
    let mut temporary = NamedTempFile::new_in(folder)?;
    temporary.write_all(raw)?;
    temporary.as_file().sync_all()?;
    temporary.persist_noclobber(path).map_err(|error| error.error)?;
    Ok(())
}

fn write_state(root: &Path, state: &State) -> Result<()>
{
    let raw = serde_json::to_vec(state)?;
    check_size(&raw)?;
    let mut temporary = NamedTempFile::new_in(root)?;
    temporary.write_all(&raw)?;
    temporary.as_file().sync_all()?;
    temporary.persist(root.join(STATE_FILE)).map_err(|error| error.error)?;
    Ok(())
}
