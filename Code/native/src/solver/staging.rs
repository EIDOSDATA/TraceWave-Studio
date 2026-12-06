//! @brief 네이티브 해석의 미게시 작업 폴더를 실행에 연결한다.

use crate::Result;
use std::fs;
use std::path::Path;
use tempfile::TempDir;
use uuid::Uuid;

const PREFIX: &str = "openems-stage-";
const OWNER: &str = "run-owner";

/// @brief 산출물을 쓰기 전에 현재 실행 ID를 미게시 폴더에 기록한다.
pub(super) fn create(root: &Path, run: Uuid) -> Result<TempDir>
{
    let owner = run.simple().to_string();
    let stage = tempfile::Builder::new().prefix(&format!("{PREFIX}{owner}-")).tempdir_in(root)?;
    fs::write(stage.path().join(OWNER), owner.as_bytes())?;
    Ok(stage)
}

/// @brief 기록자 잠금 아래서 Windows 작업 객체가 소유했던 이전 실행의 임시 폴더를 회수한다.
#[cfg(windows)]
pub(crate) fn reclaim(root: &Path, owned_runs: &std::collections::BTreeSet<Uuid>)
{
    let Ok(entries) = fs::read_dir(root) else
    {
        return;
    };
    for entry in entries.flatten()
    {
        let name = entry.file_name();
        let Some((owner, _)) = name.to_str().and_then(|name| name.strip_prefix(PREFIX))
            .and_then(|name| name.split_once('-')) else
        {
            continue;
        };
        let Ok(run) = Uuid::parse_str(owner) else
        {
            continue;
        };
        if owner != run.simple().to_string() || !owned_runs.contains(&run)
        {
            continue;
        }
        let path = entry.path();
        let marker = path.join(OWNER);
        if path.parent() != Some(root) || !fs::symlink_metadata(&path).is_ok_and(|info| info.is_dir() && !reparse(&info))
            || path.canonicalize().as_deref().ok() != Some(path.as_path())
            || !fs::symlink_metadata(&marker).is_ok_and(|info| info.is_file() && !reparse(&info))
            || !crate::project::read_limited(&marker, 32).is_ok_and(|bytes| bytes == owner.as_bytes())
        {
            continue;
        }
        // Windows가 이전 작업의 파일 핸들을 정리하는 중이면 다음 열기에서 다시 시도한다.
        let _ = fs::remove_dir_all(&path);
    }
}

#[cfg(windows)]
fn reparse(info: &fs::Metadata) -> bool
{
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

    info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(all(test,windows))]
mod tests
{
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn reclaim_leaves_legacy_unowned_and_published_files()
    {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let run = Uuid::new_v4();
        let orphan = create(&root,run).unwrap().keep();
        fs::write(orphan.join("unfinished.txt"),b"partial").unwrap();

        let unowned = create(&root,Uuid::new_v4()).unwrap().keep();
        let mismatched = create(&root,run).unwrap().keep();
        fs::write(mismatched.join(OWNER),b"other").unwrap();

        let legacy = root.join("openems-earlier");
        let published = root.join("runs").join(run.to_string());
        fs::create_dir(&legacy).unwrap();
        fs::create_dir_all(&published).unwrap();
        fs::write(published.join("manifest.json"),b"saved").unwrap();

        let owned = BTreeSet::from([run]);
        reclaim(&root,&owned);
        reclaim(&root,&owned);

        assert!(!orphan.exists());
        assert!(unowned.is_dir());
        assert!(mismatched.is_dir());
        assert!(legacy.is_dir());
        assert_eq!(fs::read(published.join("manifest.json")).unwrap(),b"saved");
    }
}
