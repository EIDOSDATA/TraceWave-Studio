//! @brief 재시작 시 다시 읽을 수 있는 작업자 경로 설정만 원자 교체에 넘긴다.

use super::{CoreResult, DesktopRuntimePaths, Error, PATHS_SCHEMA, StoredPaths};

#[cfg(test)]
mod tests;

/// @brief 경로 두 개와 스키마를 포함한 설정 JSON 전체에 적용하는 바이트 한도다.
pub(super) const BYTE_LIMIT: u64 = 64 * 1024;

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
