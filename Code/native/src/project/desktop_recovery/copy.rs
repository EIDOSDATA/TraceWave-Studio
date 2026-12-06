//! @brief 검토한 개정을 원본에서 열거나 보존 산출물과 함께 독립 사본에 게시한다.

use super::{DesktopRecoveryCandidate, DesktopRecoveryPreview, work::unfinished_work};
use crate::archive::publish_project_folder;
use crate::history::History;
use crate::project::{STATE_FILE, STATE_VERSION, State, WRITE_LOCK_FILE, read_bounded, read_verified_revision, write_atomic_state};
use uuid::Uuid;
use crate::{Error, Project, Result};
use serde_json::{Value, json};
use std::fs::{self, File, Metadata, TryLockError};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
enum CopyRevision
{
    Candidate,
    Saved,
}

impl DesktopRecoveryPreview
{
    /// @brief 미저장 개정이 없었던 프로젝트에서 검토한 저장 개정과 작업 상태를 잠금 안에서 다시 확인한다.
    pub fn open_original(&self, source: &Path) -> Result<Project>
    {
        if !matches!(self.candidate, DesktopRecoveryCandidate::Absent)
        {
            return Err(Error::Conflict("미저장 개정이 등록되어 있어 원본을 바로 열 수 없습니다."));
        }
        Project::open_checked(source, |state| {
            if state.project_id != self.project || state.head != self.saved.id || state.saved != self.saved.id
                || state.revisions.get(&state.saved).is_none_or(|item| item.sha256 != self.saved.sha256)
            {
                return Err(Error::Conflict("저장 개정이나 미저장 후보가 검토 뒤 바뀌었습니다. 다시 읽으십시오."));
            }
            require_finished_work(state)
        })
    }

    /// @brief 검토한 후보를 선택한 상위 폴더 안의 같은 이름을 쓰는 독립 복구본으로 연다.
    pub fn publish_candidate(&self, source: &Path, parent: &Path) -> Result<PathBuf>
    {
        self.publish_copy(source, parent, CopyRevision::Candidate)
    }

    /// @brief 검토한 정상 저장 개정을 선택하고 독립된 사본의 실행 취소 이력을 새로 시작한다.
    pub fn publish_saved(&self, source: &Path, parent: &Path) -> Result<PathBuf>
    {
        self.publish_copy(source, parent, CopyRevision::Saved)
    }

    fn publish_copy(&self, source: &Path, parent: &Path, selection: CopyRevision) -> Result<PathBuf>
    {
        let head = match (&self.candidate, selection)
        {
            (DesktopRecoveryCandidate::Verified { revision, .. }, _) => revision.id,
            (DesktopRecoveryCandidate::Unreadable { id, .. }, CopyRevision::Saved) => *id,
            _ => return Err(Error::Conflict("선택할 복구 후보 또는 독립 정상 저장본이 없습니다.")),
        };
        let root = source.canonicalize()?;
        let parent = parent.canonicalize()?;
        if parent.starts_with(&root)
        {
            return Err(Error::Conflict("복구본의 상위 폴더를 원본 프로젝트 밖에서 선택하십시오."));
        }
        let name = root.file_name().ok_or(Error::Schema("원본 프로젝트 폴더 이름이 필요합니다."))?;
        let target = parent.join(name);
        match fs::symlink_metadata(&target)
        {
            Ok(_) => return Err(Error::Conflict("복구본 위치에 같은 이름의 파일이나 폴더가 있습니다.")),
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            Err(error) => return Err(error.into()),
        }
        let guard = lock_existing(&root)?;
        let state_path = root.join(STATE_FILE);
        if is_link(&fs::symlink_metadata(&state_path)?)
        {
            return Err(Error::Integrity("복구할 원본의 상태 파일이 연결 경로입니다."));
        }
        let before = read_bounded(&state_path)?;
        let mut raw: Value = serde_json::from_slice(&before)?;
        let state: State = serde_json::from_value(raw.clone())?;
        if state.version != STATE_VERSION || state.project_id != self.project || state.saved != self.saved.id
            || state.head != head || state.revisions.get(&state.saved).is_none_or(|item| item.sha256 != self.saved.sha256)
            || state.revisions.get(&head).map(|item| &item.sha256) != self.head_hash.as_ref()
        {
            return Err(Error::Conflict("복구 후보 또는 저장 개정이 검토 뒤 바뀌었습니다."));
        }
        require_finished_work(&state)?;
        read_verified_revision(&root, state.project_id, state.saved, &state.revisions[&state.saved])?;
        let quarantined = inspect_copy_head(&root, &state, &self.candidate)?;
        let staging = tempfile::Builder::new().prefix(".tracewave-recovery-").tempdir_in(&parent)?;
        let staged = staging.path().join(name);
        fs::create_dir(&staged)?;
        copy_files(&root, &staged)?;
        let restored = match selection
        {
            CopyRevision::Candidate => head,
            CopyRevision::Saved =>
            {
                raw["head"] = json!(self.saved.id);
                raw["history"] = json!(History::default());
                self.saved.id
            }
        };
        raw["saved"] = json!(restored);
        if let Some(id) = quarantined
        {
            let mut excluded = state.quarantined_revisions;
            excluded.insert(id);
            raw["quarantined_revisions"] = json!(excluded);
        }
        write_atomic_state(&staged, STATE_FILE, &raw)?;
        let copy = Project::open(&staged)?;
        if copy.head() != restored || copy.saved_revision() != restored
        {
            return Err(Error::Integrity("복구 사본의 현재 개정과 저장 개정이 다릅니다."));
        }
        drop(copy);
        if read_bounded(&state_path)? != before || guard.is_none() && root.join(WRITE_LOCK_FILE).exists()
        {
            return Err(Error::Conflict("사본을 만드는 중 원본 프로젝트의 상태가 바뀌었습니다."));
        }
        publish_project_folder(&staged, &target)?;
        Ok(target)
    }
}

/// @brief 검토한 손상이 재현되면 파일과 영수증은 복사하고 해당 개정은 유효 개정에서 격리한다.
fn inspect_copy_head(root: &Path, state: &State, candidate: &DesktopRecoveryCandidate) -> Result<Option<Uuid>>
{
    let head = state.head;
    let document = state.revisions.get(&head).ok_or(Error::Integrity("후보 개정의 등록 파일 참조가 없습니다."))
        .and_then(|reference| {
            let document = read_verified_revision(root, state.project_id, head, reference)?;
            super::revision(head, reference.sha256.clone(), &document)
        });
    match candidate
    {
        DesktopRecoveryCandidate::Verified { .. } => document.map(|_| None),
        DesktopRecoveryCandidate::Unreadable { .. } => match document
        {
            Ok(_) => Err(Error::Conflict("손상 후보의 상태가 검토 뒤 달라졌습니다. 다시 읽으십시오.")),
            Err(Error::Integrity(_) | Error::Json(_) | Error::Schema(_)) => Ok(Some(head)),
            Err(Error::Io(error)) if error.kind() == ErrorKind::NotFound => Ok(Some(head)),
            Err(error) => Err(error),
        },
        DesktopRecoveryCandidate::Absent => Err(Error::Conflict("등록된 미저장 개정이 없습니다.")),
    }
}

/// @brief 원본을 열거나 복구하기 전에 작업의 영속 상태를 점검한다.
fn require_finished_work(state: &State) -> Result<()>
{
    if unfinished_work(state).into_iter().any(|count| count != 0)
    {
        return Err(Error::Conflict("끝나지 않은 작업의 상태를 확인한 뒤 복구 화면을 다시 읽으십시오."));
    }
    Ok(())
}

/// @brief 원본에 이미 설치된 잠금만 사용해 기록자와 복구 사본의 복사가 겹치지 않게 한다.
fn lock_existing(root: &Path) -> Result<Option<File>>
{
    let path = root.join(WRITE_LOCK_FILE);
    let metadata = match fs::symlink_metadata(&path)
    {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_file() || is_link(&metadata)
    {
        return Err(Error::Integrity("원본 프로젝트의 잠금 경로가 일반 파일이 아닙니다."));
    }
    let file = File::open(path)?;
    match file.try_lock()
    {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Err(Error::Conflict("이미 연 프로젝트입니다. 원본을 닫은 뒤 복구본을 만드십시오.")),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

/// @brief 원본의 디렉터리와 일반 파일의 상대 위치를 복제한다.
fn copy_files(root: &Path, destination: &Path) -> Result<()>
{
    let mut folders = vec![(root.to_owned(), destination.to_owned())];
    while let Some((source, target)) = folders.pop()
    {
        for entry in fs::read_dir(&source)?
        {
            let entry = entry?;
            let name = entry.file_name();
            if source == root && (name == STATE_FILE || name == WRITE_LOCK_FILE)
            {
                continue;
            }
            let child = entry.path();
            let output = target.join(name);
            let metadata = fs::symlink_metadata(&child)?;
            if is_link(&metadata)
            {
                return Err(Error::Integrity("복구할 원본에 연결 경로가 있습니다."));
            }
            if metadata.is_dir()
            {
                fs::create_dir(&output)?;
                folders.push((child, output));
            }
            else if metadata.is_file()
            {
                let mut source = File::open(child)?;
                let mut destination = File::create_new(output)?;
                if io::copy(&mut source, &mut destination)? != metadata.len()
                {
                    return Err(Error::Conflict("복사하는 중 원본 파일의 크기가 바뀌었습니다."));
                }
                destination.sync_all()?;
            }
            else
            {
                return Err(Error::Integrity("복구할 원본에 디렉터리나 일반 파일이 아닌 경로가 있습니다."));
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
fn is_link(metadata: &Metadata) -> bool
{
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_link(metadata: &Metadata) -> bool
{
    metadata.is_symlink()
}
