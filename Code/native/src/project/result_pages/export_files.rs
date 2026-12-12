//! @brief 결과 파일과 당시 조건을 프로젝트 경계 바깥에 함께 게시한다.

use crate::{Error, Result};
use serde_json::Value;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

pub(in crate::project) mod batch;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::{StagedFile, hold_target_folder};

#[cfg(not(windows))]
mod portable;
#[cfg(not(windows))]
use portable::{StagedFile, hold_target_folder};

pub(super) fn valid_name(name: &str) -> bool
{
    name.encode_utf16().count() <= 220 && !name.contains('/') && crate::archive::validate_path(name).is_ok()
}

pub(super) fn publish_pair(selected: &Path, workspace: &Path, content: &[u8], sidecar: &Value) -> Result<PathBuf>
{
    let (parent,name) = target_folder(selected,workspace)?;
    let _directories = hold_target_folder(&parent)?;
    let target = parent.join(name);
    let metadata = parent.join(format!("{name}.conditions.json"));
    check_missing(&target)?;
    check_missing(&metadata)?;

    let mut conditions = serde_json::to_vec_pretty(sidecar)?;
    conditions.push(b'\n');
    if conditions.len() > 1024 * 1024
    {
        return Err(Error::Resource("조건 파일의 1 MiB 저장 상한을 초과했습니다."));
    }
    let mut data_file = StagedFile::new(&parent)?;
    let mut condition_file = StagedFile::new(&parent)?;
    let saved = (|| -> Result<()> {
        data_file.write(content)?;
        condition_file.write(&conditions)?;
        data_file.publish(&target).map_err(publish_error)?;
        condition_file.publish(&metadata).map_err(publish_error)?;
        Ok(())
    })();
    if let Err(error) = saved
    {
        let data_failure = data_file.rollback().err();
        let condition_failure = condition_file.rollback().err();
        if data_failure.is_some() || condition_failure.is_some()
        {
            return Err(io::Error::other(format!("{error}\n내보내기를 완료하지 못했습니다. 새 파일의 회수 경로를 확인하세요. {} {}",
                data_failure.unwrap_or_default(), condition_failure.unwrap_or_default())).into());
        }
        return Err(error);
    }
    data_file.commit();
    condition_file.commit();
    Ok(selected.with_file_name(format!("{name}.conditions.json")))
}

/// @brief 검증 사본 하나를 외부 폴더에 넣으며 기존 파일을 덮어쓰지 않는다.
pub(in crate::project) fn publish_single(selected: &Path, workspace: &Path, content: &[u8]) -> Result<()>
{
    let (parent,name) = target_folder(selected,workspace)?;
    let _directories = hold_target_folder(&parent)?;
    let target = parent.join(name);
    check_missing(&target)?;
    let mut data = StagedFile::new(&parent)?;
    data.write(content)?;
    data.publish(&target).map_err(publish_error)?;
    data.commit();
    Ok(())
}

fn target_folder<'a>(selected: &'a Path, workspace: &Path) -> Result<(PathBuf,&'a str)>
{
    let name = selected.file_name().and_then(|name| name.to_str()).filter(|name| valid_name(name))
        .ok_or(Error::Schema("지원하지 않는 교환 파일 이름입니다. 다른 이름을 선택하세요."))?;
    if !selected.is_absolute()
    {
        return Err(Error::Schema("교환 파일에는 절대 경로가 필요합니다."));
    }
    let parent = selected.parent().ok_or(Error::Schema("교환 파일을 저장할 폴더가 필요합니다."))?.canonicalize()?;
    if inside(&parent, workspace)
    {
        return Err(Error::Conflict("프로젝트 작업 영역 밖의 폴더를 선택하세요."));
    }
    Ok((parent,name))
}

fn inside(folder: &Path, workspace: &Path) -> bool
{
    #[cfg(windows)]
    {
        use unicode_casefold::UnicodeCaseFold;

        let mut parts = folder.iter();
        workspace.iter().all(|ancestor| parts.next().is_some_and(|candidate|
            ancestor == candidate || ancestor.to_string_lossy().case_fold().eq(candidate.to_string_lossy().case_fold())))
    }
    #[cfg(not(windows))]
    {
        folder.starts_with(workspace)
    }
}

fn check_missing(path: &Path) -> Result<()>
{
    match fs::symlink_metadata(path)
    {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
        Ok(_) => Err(Error::Conflict("교환 파일 또는 조건 파일이 이미 있습니다. 다른 이름을 선택하세요.")),
    }
}

fn publish_error(error: io::Error) -> Error
{
    if error.kind() == ErrorKind::AlreadyExists
    {
        return Error::Conflict("교환 파일 또는 조건 파일이 이미 있습니다. 다른 이름을 선택하세요.");
    }
    error.into()
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    #[test]
    fn publication_preserves_existing_conditions_and_disallows_project_workspace()
    {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("원본");
        fs::create_dir(&workspace).unwrap();
        let workspace = workspace.canonicalize().unwrap();
        let files = root.path().join("내보내기");
        fs::create_dir(&files).unwrap();
        let name = "과거 자료.s1p";
        let target = files.join(name);
        let conditions = files.join(format!("{name}.conditions.json"));
        let record = json!({"case":"이전 계산"});
        assert!(matches!(publish_pair(&workspace.join(name), &workspace, b"source", &record), Err(Error::Conflict(_))));
        fs::write(&conditions, b"prior conditions").unwrap();
        assert!(matches!(publish_pair(&target, &workspace, b"network", &record), Err(Error::Conflict(_))));
        assert!(!target.exists());
        assert_eq!(fs::read(&conditions).unwrap(), b"prior conditions");
        fs::remove_file(&conditions).unwrap();
        assert_eq!(publish_pair(&target, &workspace, b"network", &record).unwrap(), conditions);
        assert_eq!(fs::read(&target).unwrap(), b"network");
        assert_eq!(serde_json::from_slice::<Value>(&fs::read(&conditions).unwrap()).unwrap(), record);
        assert!(matches!(publish_pair(&target, &workspace, b"new network", &record), Err(Error::Conflict(_))));
        assert_eq!(fs::read(&target).unwrap(), b"network");
        assert_eq!(fs::read_dir(&files).unwrap().count(), 2);
    }

    #[test]
    fn rollback_after_a_racing_second_file_removes_the_new_first_file()
    {
        let folder = tempfile::tempdir().unwrap();
        let parent = folder.path().canonicalize().unwrap();
        let mut first = StagedFile::new(&parent).unwrap();
        let mut second = StagedFile::new(&parent).unwrap();
        first.write(b"network").unwrap();
        second.write(b"new conditions").unwrap();
        let output = parent.join("network.s1p");
        let conflict = parent.join("network.s1p.conditions.json");
        first.publish(&output).unwrap();
        fs::write(&conflict, b"existing conditions").unwrap();
        assert!(second.publish(&conflict).is_err());
        first.rollback().unwrap();
        second.rollback().unwrap();
        assert!(!output.exists());
        assert_eq!(fs::read(conflict).unwrap(), b"existing conditions");
        assert_eq!(fs::read_dir(parent).unwrap().count(), 1);
    }
}
