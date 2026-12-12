//! @brief 불변 파일을 모두 준비한 뒤 마지막 상태 게시가 실패한 경우에만 새 파일을 회수한다.

use super::{StagedFile, hold_target_folder};
use crate::{Error, Result};
use std::io;
use std::path::PathBuf;

/// @brief 기존 파일을 덮어쓰지 않으며 마지막 상태 교체에 성공하면 모든 파일을 확정한다.
/// @param finish 상태를 교체한 뒤에는 추가 오류를 반환하지 않는 최종 게시 작업이다.
pub(in crate::project) fn publish(files: Vec<(PathBuf, &[u8])>, finish: impl FnOnce() -> Result<()>) -> Result<()>
{
    let mut folders = Vec::new();
    let mut pending = Vec::with_capacity(files.len());
    let result = (|| -> Result<()>
    {
        for (path, bytes) in files
        {
            let parent = path.parent().ok_or(Error::Integrity("불변 파일의 게시 폴더가 필요합니다."))?;
            folders.push(hold_target_folder(parent)?);
            let mut staged = StagedFile::new(parent)?;
            staged.write(bytes)?;
            pending.push((staged, path));
        }
        for (staged, path) in &mut pending
        {
            staged.publish(path)?;
        }
        finish()
    })();
    if let Err(error) = result
    {
        let mut failed = 0;
        for (staged, _) in pending.iter_mut().rev()
        {
            if staged.rollback().is_err()
            {
                failed += 1;
            }
        }
        if failed != 0
        {
            return Err(io::Error::other(format!("{error}\n새로 작성한 파일 {failed}개의 회수를 확인하지 못했습니다.")).into());
        }
        return Err(error);
    }
    for (staged, _) in &mut pending
    {
        staged.commit();
    }
    Ok(())
}
