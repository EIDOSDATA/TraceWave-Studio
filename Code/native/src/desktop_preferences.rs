//! @brief 사용자별 표시와 키보드 설정을 로컬 앱 상태에 기록한다.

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
    pub use_studio_colors: bool,
    pub hide_status_symbols: bool,
    pub shortcuts: DesktopShortcuts,
}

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
        row.preferences.shortcuts.validate()?;
        Ok(row.preferences)
    }

    /// @brief 사용자가 편집을 시작할 때 읽은 설정과 비교하고 전체 파일을 원자적으로 교체한다.
    pub fn apply(self, settings: &Path, expected: Self) -> Result<()>
    {
        self.shortcuts.validate()?;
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

    /// @brief 이전 사용자의 파일은 기존 값과 기본 단축키를 유지하고 충돌한 설정은 저장하지 않는다.
    #[test]
    fn keeps_legacy_preferences_and_rejects_shortcut_collision()
    {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(FILE);
        let legacy = br#"{"schema":1,"preferences":{"larger_controls":true,"keyboard_hints":true}}"#;
        fs::write(&file, legacy).unwrap();
        let defaults = DesktopPreferences::read(folder.path()).unwrap();
        assert!(defaults.larger_controls && defaults.keyboard_hints);
        assert_eq!(defaults.shortcuts, DesktopShortcuts::default());

        let collision = DesktopPreferences {
            shortcuts: DesktopShortcuts { palette: 6, ..defaults.shortcuts },
            ..defaults
        };
        assert!(matches!(collision.apply(folder.path(), defaults), Err(Error::Conflict(_))));
        assert_eq!(fs::read(&file).unwrap(), legacy);

        let selected = DesktopPreferences {
            shortcuts: DesktopShortcuts { palette: 8, region: 7, rename: 4 },
            ..defaults
        };
        selected.apply(folder.path(), defaults).unwrap();
        assert_eq!(DesktopPreferences::read(folder.path()).unwrap(), selected);
    }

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
