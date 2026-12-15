//! @brief 재시작 시 다시 읽을 수 있는 작업자 경로 설정만 원자 교체에 넘긴다.

use super::{CoreResult, DesktopRuntimePaths, Error, PATHS_FILE, PATHS_LOCK, PATHS_SCHEMA, StoredPaths};
use crate::project::write_atomic_state;
use std::path::Path;

#[cfg(test)]
mod tests;

/// @brief 경로 두 개와 스키마를 포함한 설정 JSON 전체에 적용하는 바이트 한도다.
pub(super) const BYTE_LIMIT: u64 = 64 * 1024;

impl DesktopRuntimePaths
{
    /// @brief 기존 호출에는 설정 변경과 잠금 점유를 모두 충돌 오류로 전달한다.
    pub fn save(&self, settings: &Path, expected: &Self) -> CoreResult<()>
    {
        if !self.save_if_unchanged(settings, expected)?
        {
            return Err(Error::Conflict("다른 창에서 작업자 경로가 바뀌어 저장하지 않았습니다. 후보를 적어 둔 뒤 Studio를 다시 시작해 저장된 경로를 확인하십시오."));
        }
        Ok(())
    }

    /// @brief 잠금을 보유한 상태에서 저장 기준을 대조하고 일치할 때만 원자 교체한다.
    /// @return 저장하면 참, 다른 창이 저장한 선택이 기준과 다르면 거짓이다. 일시적 잠금은 오류로 알린다.
    #[must_use = "다른 창이 설정을 변경한 경우 현재 후보를 적용하면 안 됩니다."]
    pub fn save_if_unchanged(&self, settings: &Path, expected: &Self) -> CoreResult<bool>
    {
        self.validate()?;
        let _guard = crate::settings_lock::acquire(settings, PATHS_LOCK)?;
        if &Self::read_saved(settings)? != expected
        {
            return Ok(false);
        }
        let stored = StoredPaths::for_save(self)?;
        write_atomic_state(settings, PATHS_FILE, &stored)?;
        Ok(true)
    }
}

impl StoredPaths
{
    /// @brief 저장 직전 경로의 널 문자와 JSON 이스케이프를 포함한 실제 크기를 확인한다.
    /// @details 기존 설정을 열어 잘못된 경로를 수정할 수 있도록 새로 저장할 값만 검사한다.
    pub(super) fn for_save(paths: &DesktopRuntimePaths) -> CoreResult<Self>
    {
        for path in [&paths.cad, &paths.openems].into_iter().flatten()
        {
            let bytes = path.as_os_str().as_encoded_bytes();
            if bytes.len() as u64 > BYTE_LIMIT
            {
                return Err(Error::Resource("작업자 경로 설정의 64 KiB 한도를 초과했습니다."));
            }
            if bytes.contains(&0)
            {
                return Err(Error::Schema("작업자 경로에 널 문자를 사용할 수 없습니다."));
            }
        }
        let stored = Self { schema: PATHS_SCHEMA, paths: paths.clone() };
        if serde_json::to_vec(&stored)?.len() as u64 > BYTE_LIMIT
        {
            return Err(Error::Resource("작업자 경로 설정의 64 KiB 한도를 초과했습니다."));
        }
        Ok(stored)
    }
}
