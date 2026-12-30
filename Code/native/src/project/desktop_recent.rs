//! @brief 로컬 최근 프로젝트 목록과 저장 개정의 읽기 전용 확인을 관리한다.

use super::{DesktopProjectHeader, WRITE_LOCK_FILE, read_limited, read_verified_revision, write_atomic_state};
use crate::{Error, Project, Result};
use serde::{Deserialize, Serialize};
use std::fs::{File, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[cfg(test)]
mod tests;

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project_id: Option<Uuid>,
}

/// @brief 최근에 연 경로와 그 경로에서 마지막으로 확인한 저장 개정을 표시한다.
#[derive(Clone)]
pub struct DesktopRecentProject
{
    pub path: PathBuf,
    pub name: String,
    pub saved_revision: Uuid,
    pub revision_time: Option<String>,
    pub status: DesktopRecentStatus,
    project_id: Option<Uuid>,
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
        Self::remember_at(settings, project, None)
    }

    /// @brief 같은 프로젝트가 열린 뒤 최근 목록의 이전 경로를 새 경로로 연결한다.
    pub fn remember_relocated(&self, settings: &Path, project: &Path) -> Result<()>
    {
        Self::remember_at(settings, project, Some(self))
    }

    fn remember_at(settings: &Path, project: &Path, previous: Option<&Self>) -> Result<()>
    {
        let entry = saved_entry(project.canonicalize()?, None)?;
        let _guard = crate::settings_lock::acquire(settings, RECENT_LOCK)?;
        let mut entries = read_recent(settings)?;
        entries.retain(|item| item.path != entry.path && !previous.is_some_and(|previous| {
            item.path == previous.path && match (item.project_id, previous.project_id)
            {
                (Some(current), Some(expected)) => current == expected,
                _ => item.saved_revision == previous.saved_revision,
            }
        }));
        entries.insert(0, entry);
        entries.truncate(MAX_RECENT);
        write_atomic_state(settings, RECENT_FILE, &entries)
    }

    /// @brief 이전에 확인한 저장 개정과 소유 프로젝트를 새 폴더에서 같은 기록자 잠금으로 확인한다.
    pub fn open_relocated(&self, path: &Path) -> Result<Project>
    {
        let root = path.canonicalize()?;
        let header = DesktopProjectHeader::read(&root)?;
        if self.project_id.is_some_and(|id| id != header.project_id)
        {
            return Err(Error::Conflict("최근 항목과 다른 프로젝트입니다."));
        }
        verify_recent_revision(&header, &root, self.saved_revision)?;
        Project::open_checked(&root, |state| {
            if state.project_id != header.project_id || state.saved != header.saved || state.head != header.head
            {
                return Err(Error::Conflict("새 위치의 프로젝트 상태가 바뀌었습니다. 다시 선택하십시오."));
            }
            let revision = state.revisions.get(&self.saved_revision)
                .filter(|revision| revision.sha256 == header.revisions[&self.saved_revision].sha256)
                .ok_or(Error::Conflict("최근 항목의 저장 개정이 검토 뒤 바뀌었습니다."))?;
            read_verified_revision(&root, state.project_id, self.saved_revision, revision)?;
            if state.head != state.saved
            {
                return Err(Error::Conflict("새 위치에 미저장 개정이 있습니다. 복구 후보 확인에서 해당 폴더를 선택하십시오."));
            }
            Ok(())
        })
    }

    fn inspect(cached: RecentEntry) -> Self
    {
        let legacy_revision = cached.project_id.is_none().then_some(cached.saved_revision);
        let (entry, status) = match saved_entry(cached.path.clone(), legacy_revision)
        {
            Ok(entry) if cached.project_id.is_some() && cached.project_id != entry.project_id =>
                (cached, DesktopRecentStatus::Missing),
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
            Err(Error::Conflict(_)) => (cached, DesktopRecentStatus::Missing),
            Err(Error::Io(error)) if error.kind() == ErrorKind::NotFound => (cached, DesktopRecentStatus::Missing),
            Err(_) => (cached, DesktopRecentStatus::Invalid),
        };
        Self { path: entry.path, name: entry.name, saved_revision: entry.saved_revision,
            revision_time: entry.revision_time, status, project_id: entry.project_id }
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

/// @brief 저장 개정이 없는 폴더와 등록된 원문이 손상된 폴더를 구별한다.
fn verify_recent_revision(header: &DesktopProjectHeader, root: &Path, revision: Uuid) -> Result<()>
{
    if !header.revisions.contains_key(&revision)
    {
        return Err(Error::Conflict("최근 항목의 저장 개정을 선택한 위치에서 찾을 수 없습니다."));
    }
    header.read_document(root, revision)?;
    Ok(())
}

/// @brief 소유자 없는 구형 항목은 이전 저장 개정도 이 프로젝트에서 검증돼야 새 저장값을 표시한다.
fn saved_entry(root: PathBuf, legacy_revision: Option<Uuid>) -> Result<RecentEntry>
{
    let state = DesktopProjectHeader::read(&root)?;
    let document = state.read_document(&root, state.saved)?;
    if let Some(previous) = legacy_revision && previous != state.saved
    {
        verify_recent_revision(&state, &root, previous)?;
    }
    let name = document["metadata"]["name"].as_str().ok_or(Error::Schema("프로젝트 이름이 필요합니다."))?.to_owned();
    let revision_time = document["metadata"]["modified_at"].as_str().map(str::to_owned);
    Ok(RecentEntry { path: root, name, saved_revision: state.saved, revision_time, project_id: Some(state.project_id) })
}

/// @brief 이미 존재하는 잠금 파일만 잠깐 조회하고 일반 폴더에 새 파일을 만들지 않는다.
fn writer_locked(root: &Path) -> Result<bool>
{
    let file = match File::open(root.join(WRITE_LOCK_FILE))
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
