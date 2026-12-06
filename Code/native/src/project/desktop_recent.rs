//! @brief 로컬 최근 프로젝트 목록과 저장 개정의 읽기 전용 확인을 관리한다.

use super::{Revision, STATE_FILE, STATE_VERSION, read_limited, read_verified_revision, write_atomic_state};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const RECENT_FILE: &str = "recent-projects.json";
const RECENT_LOCK: &str = "recent-projects.lock";
const MAX_RECENT: usize = 12;

#[derive(Clone, Copy)]
pub enum DesktopRecentStatus
{
    Available,
    Locked,
    Missing,
    Invalid,
}

#[derive(Clone, Deserialize, Serialize)]
struct RecentEntry
{
    path: PathBuf,
    name: String,
    saved_revision: Uuid,
    revision_time: Option<String>,
}

/// @brief 최근에 연 경로와 그 경로에서 마지막으로 확인한 저장 개정을 표시한다.
pub struct DesktopRecentProject
{
    pub path: PathBuf,
    pub name: String,
    pub saved_revision: Uuid,
    pub revision_time: Option<String>,
    pub status: DesktopRecentStatus,
}

impl DesktopRecentProject
{
    /// @brief 최근 목록을 읽고 각 폴더의 저장 원본을 쓰기 없이 확인한다.
    pub fn load(settings: &Path) -> Result<Vec<Self>>
    {
        Ok(read_recent(settings)?.into_iter().map(Self::inspect).collect())
    }

    /// @brief 열기에 성공한 경로를 최근 목록에 올리고 동시에 열린 앱의 목록 갱신을 직렬화한다.
    pub fn remember(settings: &Path, project: &Path) -> Result<()>
    {
        let entry = saved_entry(project.canonicalize()?)?;
        fs::create_dir_all(settings)?;
        let guard = OpenOptions::new().read(true).write(true).create(true).truncate(false)
            .open(settings.join(RECENT_LOCK))?;
        guard.lock()?;
        let mut entries = read_recent(settings)?;
        entries.retain(|item| item.path != entry.path);
        entries.insert(0, entry);
        entries.truncate(MAX_RECENT);
        write_atomic_state(settings, RECENT_FILE, &entries)
    }

    fn inspect(cached: RecentEntry) -> Self
    {
        let (entry, status) = match saved_entry(cached.path.clone())
        {
            Ok(entry) =>
            {
                let status = match writer_locked(&entry.path)
                {
                    Ok(true) => DesktopRecentStatus::Locked,
                    Ok(false) => DesktopRecentStatus::Available,
                    Err(_) => DesktopRecentStatus::Invalid,
                };
                (entry, status)
            }
            Err(Error::Io(error)) if error.kind() == ErrorKind::NotFound => (cached, DesktopRecentStatus::Missing),
            Err(_) => (cached, DesktopRecentStatus::Invalid),
        };
        Self { path: entry.path, name: entry.name, saved_revision: entry.saved_revision,
            revision_time: entry.revision_time, status }
    }
}

fn read_recent(settings: &Path) -> Result<Vec<RecentEntry>>
{
    let raw = match read_limited(&settings.join(RECENT_FILE), super::MAX_DOCUMENT_BYTES)
    {
        Ok(raw) => raw,
        Err(Error::Io(error)) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let entries: Vec<_> = serde_json::from_slice(&raw)?;
    if entries.len() > MAX_RECENT
    {
        return Err(Error::Resource("저장된 최근 프로젝트 수가 허용 범위를 벗어났습니다."));
    }
    Ok(entries)
}

#[derive(Deserialize)]
struct SavedHeader
{
    version: String,
    project_id: Uuid,
    saved: Uuid,
    revisions: BTreeMap<Uuid, Revision>,
}

fn saved_entry(root: PathBuf) -> Result<RecentEntry>
{
    let raw = read_limited(&root.join(STATE_FILE), super::MAX_DOCUMENT_BYTES)?;
    let state: SavedHeader = serde_json::from_slice(&raw)?;
    if state.version != STATE_VERSION
    {
        return Err(Error::Version("지원하지 않는 저장 프로젝트 형식입니다."));
    }
    let revision = state.revisions.get(&state.saved).ok_or(Error::Integrity("저장 개정을 찾을 수 없습니다."))?;
    let document = read_verified_revision(&root, state.project_id, state.saved, revision)?;
    let name = document["metadata"]["name"].as_str().ok_or(Error::Schema("프로젝트 이름이 필요합니다."))?.to_owned();
    let revision_time = document["metadata"]["modified_at"].as_str().map(str::to_owned);
    Ok(RecentEntry { path: root, name, saved_revision: state.saved, revision_time })
}

/// @brief 이미 존재하는 잠금 파일만 잠깐 조회하고 일반 폴더에 새 파일을 만들지 않는다.
fn writer_locked(root: &Path) -> Result<bool>
{
    let file = match File::open(root.join(".write.lock"))
    {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    match file.try_lock()
    {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}
