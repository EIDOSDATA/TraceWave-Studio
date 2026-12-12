//! @brief 사용자 설정의 종류별로 별도 저장 잠금을 획득한다.

use crate::{Error, Result};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::Path;

/// @brief 저장자가 이미 있으면 무기한 기다리지 않고 수정 중인 입력을 다시 적용할 수 있도록 알린다.
/// @return 저장할 원문을 읽기 전부터 원자 교체가 끝날 때까지 보유할 파일이다.
pub(crate) fn acquire(settings: &Path, name: &str) -> Result<File>
{
    fs::create_dir_all(settings)?;
    let guard = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(settings.join(name))?;
    guard.try_lock().map_err(|error| match error
    {
        TryLockError::WouldBlock => Error::Conflict("다른 창에서 사용자 설정을 저장 중입니다. 잠시 후 다시 시도하십시오."),
        TryLockError::Error(error) => Error::Io(error),
    })?;
    Ok(guard)
}

#[cfg(test)]
mod tests
{
    use super::*;
    use crate::{DesktopRecentProject, DesktopRuntimePaths, Project};

    /// @brief 작업자 경로와 최근 프로젝트를 따로 잠그고 기존 값을 보존한 채 같은 요청을 재시도한다.
    #[test]
    fn busy_settings_do_not_block_other_files_or_replace_saved_values() -> Result<()>
    {
        let root = tempfile::tempdir()?;
        let settings = root.path().join("설정");
        let path = root.path().join("저장 프로젝트");
        let input = serde_json::from_slice(include_bytes!("../tests/fixtures/initial.json"))?;
        drop(Project::create(&path, &input)?);
        let previous = DesktopRuntimePaths::default();
        let paths = DesktopRuntimePaths { cad: Some(root.path().join("작업자.exe")), openems: None };
        let worker = acquire(&settings, "studio-runtime-paths.lock")?;
        assert!(matches!(paths.save(&settings, &previous), Err(Error::Conflict(_))));
        assert!(DesktopRuntimePaths::read_saved(&settings)? == previous);
        DesktopRecentProject::remember(&settings, &path)?;
        let before = fs::read(settings.join("recent-projects.json"))?;
        let recent = acquire(&settings, "recent-projects.lock")?;
        assert!(matches!(DesktopRecentProject::remember(&settings, &path), Err(Error::Conflict(_))));
        assert_eq!(fs::read(settings.join("recent-projects.json"))?, before);
        drop(worker);
        paths.save(&settings, &previous)?;
        assert!(DesktopRuntimePaths::read_saved(&settings)? == paths);
        drop(recent);
        DesktopRecentProject::remember(&settings, &path)?;
        assert_eq!(DesktopRecentProject::load(&settings)?.len(), 1);
        Ok(())
    }
}
