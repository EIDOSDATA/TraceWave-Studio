//! @brief Windows 파일 핸들로 교환 파일을 게시하고 해당 파일만 실패 시 회수한다.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::mem::{offset_of, size_of};
use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle};
use std::path::{Path, PathBuf};
use uuid::Uuid;
use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_RENAME_INFO, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FileDispositionInfo, FileRenameInfo, SetFileInformationByHandle,
};

/// @brief 선택한 실제 상위 폴더의 이름 변경을 파일 게시가 끝날 때까지 막는다.
pub(super) fn hold_target_folder(folder: &Path) -> io::Result<Vec<File>>
{
    let directories = folder.ancestors().map(|part| OpenOptions::new().access_mode(0).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(part)).collect::<io::Result<Vec<_>>>()?;
    if folder.canonicalize()? != folder
    {
        return Err(io::Error::other("저장 폴더의 실제 경로가 바뀌었습니다."));
    }
    Ok(directories)
}

pub(super) struct StagedFile
{
    file: Option<File>,
    path: PathBuf,
}

impl StagedFile
{
    pub(super) fn new(folder: &Path) -> io::Result<Self>
    {
        let path = folder.join(format!(".tracewave-export-{}.tmp", Uuid::new_v4()));
        let file = OpenOptions::new().write(true).create_new(true).access_mode(GENERIC_READ | GENERIC_WRITE | DELETE)
            .share_mode(FILE_SHARE_READ).open(&path)?;
        Ok(Self {file:Some(file), path})
    }

    pub(super) fn write(&mut self, bytes: &[u8]) -> io::Result<()>
    {
        let file = self.file.as_mut().expect("쓰기 전 교환 파일 핸들이 필요합니다.");
        file.write_all(bytes)?;
        file.sync_all()
    }

    pub(super) fn publish(&mut self, target: &Path) -> io::Result<()>
    {
        let uri = target.as_os_str().encode_wide().collect::<Vec<_>>();
        let offset = offset_of!(FILE_RENAME_INFO, FileName);
        let size = offset + (uri.len() + 1) * size_of::<u16>();
        let mut aligned = vec![0usize; size.div_ceil(size_of::<usize>())];
        let info = aligned.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        let file = self.file.as_ref().expect("게시 전 교환 파일 핸들이 필요합니다.");
        // FILE_RENAME_INFO의 고정 머리 뒤에 NUL로 끝나는 UTF-16 경로를 채운다.
        let renamed = unsafe {
            (*info).FileNameLength = (uri.len() * size_of::<u16>()) as u32;
            let name = info.cast::<u8>().add(offset).cast::<u16>();
            std::ptr::copy_nonoverlapping(uri.as_ptr(), name, uri.len());
            SetFileInformationByHandle(file.as_raw_handle(), FileRenameInfo, info.cast(), size as u32)
        };
        if renamed == 0
        {
            return Err(io::Error::last_os_error());
        }
        self.path = target.to_owned();
        Ok(())
    }

    pub(super) fn rollback(&mut self) -> std::result::Result<(), String>
    {
        if let Some(file) = self.file.take()
        {
            let info = FILE_DISPOSITION_INFO { DeleteFile: true };
            // 생성 때부터 유지한 핸들로 해당 파일만 삭제 예약한다.
            let removed = unsafe {
                SetFileInformationByHandle(file.as_raw_handle(), FileDispositionInfo, (&raw const info).cast(),
                    size_of::<FILE_DISPOSITION_INFO>() as u32)
            };
            if removed == 0
            {
                return Err(self.path.display().to_string());
            }
        }
        Ok(())
    }

    pub(super) fn commit(&mut self)
    {
        self.file.take();
    }
}

impl Drop for StagedFile
{
    fn drop(&mut self)
    {
        let _ = self.rollback();
    }
}
