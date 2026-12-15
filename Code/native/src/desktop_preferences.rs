//! @brief 사용자별 표시와 키보드 설정을 로컬 앱 상태에 기록한다.

use crate::project::{read_limited, write_atomic_state};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::Path;

mod docking;
mod shortcuts;
pub use docking::DesktopDocking;
pub use shortcuts::DesktopShortcuts;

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

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Stored
{
    schema: u16,
    preferences: DesktopPreferences,
    #[serde(default, skip_serializing_if = "DesktopDocking::is_default")]
    docking: DesktopDocking,
}

impl DesktopPreferences
{
    /// @brief 사용자별 파일을 읽고 처음 시작하는 경우 기본값을 반환한다.
    pub fn read(settings: &Path) -> Result<Self>
    {
        Self::read_with_docking(settings).map(|(preferences, _)| preferences)
    }

    /// @brief 같은 파일에서 화면 설정과 작업대 배치를 한 번에 읽고 구형 파일은 그대로 유지한다.
    pub fn read_with_docking(settings: &Path) -> Result<(Self, DesktopDocking)>
    {
        let raw = match read_limited(&settings.join(FILE), 4096)
        {
            Ok(raw) => raw,
            Err(Error::Io(error)) if error.kind() == ErrorKind::NotFound => return Ok((Self::default(), DesktopDocking::default())),
            Err(error) => return Err(error),
        };
        let row: Stored = serde_json::from_slice(&raw)?;
        if row.schema != SCHEMA
        {
            return Err(Error::Version("환경설정 파일의 버전을 지원하지 않습니다."));
        }
        row.preferences.shortcuts.validate()?;
        Ok((row.preferences, row.docking))
    }

    /// @brief 기존 표시 설정 호출자는 저장 중인 배치를 변경하지 않는다.
    pub fn apply(self, settings: &Path, expected: Self) -> Result<()>
    {
        Self::require_current(self.persist(settings, expected, None)?)
    }

    /// @brief 배치를 편집하는 설정 창은 읽었던 화면과 배치가 모두 일치할 때만 저장한다.
    pub fn apply_with_docking(
        self, settings: &Path, expected: Self, docking: DesktopDocking, prior: DesktopDocking,
    ) -> Result<()>
    {
        Self::require_current(self.apply_with_docking_if_unchanged(settings, expected, docking, prior)?)
    }

    /// @brief 기존 호출자에게는 저장 기준이 달라지면 종전과 같은 충돌 오류를 반환한다.
    fn require_current(unchanged: bool) -> Result<()>
    {
        if !unchanged
        {
            return Err(Error::Conflict("다른 창에서 환경설정을 바꿨습니다. 설정 창을 다시 여십시오."));
        }
        Ok(())
    }

    /// @brief 두 설정이 모두 읽었던 값일 때만 함께 적용한다. 잠금이나 검증 오류는 따로 반환한다.
    /// @return 적용에 성공하면 참, 외부에서 표시 설정이나 배치를 바꾸었으면 거짓이다.
    #[must_use = "다른 창에서 환경설정을 바꾸었으면 초안을 적용할 수 없습니다."]
    pub fn apply_with_docking_if_unchanged(
        self, settings: &Path, expected: Self, docking: DesktopDocking, prior: DesktopDocking,
    ) -> Result<bool>
    {
        self.persist(settings, expected, Some((docking, prior)))
    }

    /// @brief 공유 잠금 안에서 마지막 값을 확인하고 동일한 원자 교체로 두 설정을 함께 기록한다.
    fn persist(self, settings: &Path, expected: Self, change: Option<(DesktopDocking, DesktopDocking)>) -> Result<bool>
    {
        self.shortcuts.validate()?;
        let _guard = crate::settings_lock::acquire(settings, LOCK)?;
        let (current, original) = Self::read_with_docking(settings)?;
        if current != expected || change.is_some_and(|(_, prior)| prior != original)
        {
            return Ok(false);
        }
        let docking = change.map_or(original, |(next, _)| next);
        if self == expected && docking == original && settings.join(FILE).is_file()
        {
            return Ok(true);
        }
        write_atomic_state(settings, FILE, &Stored { schema: SCHEMA, preferences: self, docking })?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests
{
    mod accessibility;
    mod docking;
    mod persistence;

    use std::fs;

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
