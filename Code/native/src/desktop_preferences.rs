//! @brief 사용자별 표시 설정과 동시 적용을 로컬 앱 상태에 기록한다.

use crate::project::{read_limited, write_atomic_state};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
use std::path::Path;

const FILE: &str = "studio-preferences.json";
const LOCK: &str = "studio-preferences.lock";
const SCHEMA: u16 = 1;

/// @brief 현재 사용자에게 적용할 데스크톱 표시 설정이다.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DesktopPreferences
{
    pub larger_controls: bool,
    pub keyboard_hints: bool,
    pub strong_input_focus: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Stored
{
    schema: u16,
    preferences: DesktopPreferences,
}

impl DesktopPreferences
{
    /// @brief 사용자별 파일을 읽고 처음 시작하는 경우 기본값을 반환한다.
    pub fn read(settings: &Path) -> Result<Self>
    {
        let raw = match read_limited(&settings.join(FILE), 4096)
        {
            Ok(raw) => raw,
            Err(Error::Io(error)) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let row: Stored = serde_json::from_slice(&raw)?;
        if row.schema != SCHEMA
        {
            return Err(Error::Version("환경설정 파일의 버전을 지원하지 않습니다."));
        }
        Ok(row.preferences)
    }

    /// @brief 사용자가 편집을 시작할 때 읽은 설정과 비교하고 전체 파일을 원자적으로 교체한다.
    pub fn apply(self, settings: &Path, expected: Self) -> Result<()>
    {
        fs::create_dir_all(settings)?;
        let guard = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(settings.join(LOCK))?;
        guard.lock()?;
        if Self::read(settings)? != expected
        {
            return Err(Error::Conflict("다른 창에서 환경설정을 바꿨습니다. 설정 창을 다시 여십시오."));
        }
        write_atomic_state(settings, FILE, &Stored {schema:SCHEMA, preferences:self})
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 이전 읽기값으로 다른 창에서 저장한 사용자 값을 덮어쓰지 않는다.
    #[test]
    fn keeps_preferences_after_stale_update()
    {
        let folder = tempfile::tempdir().unwrap();
        let defaults = DesktopPreferences::read(folder.path()).unwrap();
        let larger = DesktopPreferences {larger_controls:true, ..defaults};
        let focus = DesktopPreferences {strong_input_focus:true, ..defaults};
        larger.apply(folder.path(),defaults).unwrap();
        assert!(matches!(focus.apply(folder.path(),defaults), Err(Error::Conflict(_))));
        assert_eq!(DesktopPreferences::read(folder.path()).unwrap(),larger);
        defaults.apply(folder.path(),larger).unwrap();
        assert_eq!(DesktopPreferences::read(folder.path()).unwrap(),defaults);
    }
}
