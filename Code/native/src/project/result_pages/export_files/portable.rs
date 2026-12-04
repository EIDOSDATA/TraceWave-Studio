//! @brief 일반 파일 시스템의 덮어쓰기 금지 게시와 회수 경계를 적용한다.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

pub(super) fn hold_target_folder(folder: &Path) -> io::Result<File>
{
    File::open(folder)
}

pub(super) struct StagedFile
{
    temporary: Option<NamedTempFile>,
    published: Option<(File, PathBuf)>,
}

impl StagedFile
{
    pub(super) fn new(folder: &Path) -> io::Result<Self>
    {
        let temporary = tempfile::Builder::new().prefix(".tracewave-export-").tempfile_in(folder)?;
        Ok(Self {temporary:Some(temporary), published:None})
    }

    pub(super) fn write(&mut self, bytes: &[u8]) -> io::Result<()>
    {
        let file = self.temporary.as_mut().expect("쓰기 전 교환 임시 파일이 필요합니다.");
        file.write_all(bytes)?;
        file.as_file().sync_all()
    }

    pub(super) fn publish(&mut self, target: &Path) -> io::Result<()>
    {
        let temporary = self.temporary.take().expect("게시 전 교환 임시 파일이 필요합니다.");
        match temporary.persist_noclobber(target)
        {
            Ok(file) =>
            {
                self.published = Some((file, target.to_owned()));
                Ok(())
            }
            Err(error) =>
            {
                self.temporary = Some(error.file);
                Err(error.error)
            }
        }
    }

    pub(super) fn rollback(&mut self) -> std::result::Result<(), String>
    {
        if let Some(temporary) = self.temporary.take()
        {
            let path = temporary.path().display().to_string();
            return temporary.close().map_err(|_| path);
        }
        if let Some((file, path)) = self.published.take()
        {
            let current = match fs::symlink_metadata(&path)
            {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(_) => return Err(path.display().to_string()),
            };
            if !same_file(&file, &current)
            {
                return Err(path.display().to_string());
            }
            fs::remove_file(&path).map_err(|_| path.display().to_string())?;
        }
        Ok(())
    }

    pub(super) fn commit(&mut self)
    {
        self.published.take();
    }
}

#[cfg(unix)]
fn same_file(file: &File, current: &fs::Metadata) -> bool
{
    use std::os::unix::fs::MetadataExt;

    current.is_file() && file.metadata().is_ok_and(|old| old.dev() == current.dev() && old.ino() == current.ino())
}

#[cfg(not(unix))]
fn same_file(_file: &File, _current: &fs::Metadata) -> bool
{
    false
}
