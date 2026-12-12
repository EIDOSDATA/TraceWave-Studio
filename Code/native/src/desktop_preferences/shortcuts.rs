//! @brief 바꿀 수 있는 단축키 세 개의 기본값과 충돌 규칙을 관리한다.

use crate::{Error, Result};
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

/// @brief 다시 지정할 수 있는 키를 저장한다. 팔레트의 0은 Ctrl+Shift+P를 뜻한다.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DesktopShortcuts
{
    pub palette: u8,
    pub region: u8,
    pub rename: u8,
}

impl Default for DesktopShortcuts
{
    fn default() -> Self
    {
        Self { palette: 0, region: 6, rename: 2 }
    }
}

impl DesktopShortcuts
{
    /// @brief 편집과 운영체제 키 조합을 보존하고 지정 범위 내의 중복을 금지한다.
    pub fn validate(self) -> Result<()>
    {
        let allowed = |key| (2..=9).contains(&key);
        if self.palette != 0 && !allowed(self.palette) || !allowed(self.region) || !allowed(self.rename)
        {
            return Err(Error::Schema("단축키는 F2부터 F9까지 지정할 수 있습니다."));
        }
        if self.palette == self.region || self.palette == self.rename || self.region == self.rename
        {
            return Err(Error::Conflict("이미 다른 명령에 지정된 단축키입니다."));
        }
        Ok(())
    }
}
