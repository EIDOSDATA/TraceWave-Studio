//! @brief 사용자 단축키의 범위·충돌과 저장한 키보드 설정을 대조한다.

use super::DesktopShortcuts;
use crate::canonical::sha256;
use crate::desktop_preferences::{DesktopPreferences, FILE};
use crate::Error;
use std::fs;
use std::path::PathBuf;

/// @brief 팔레트의 기본 조합을 포함한 모든 허용 조합과 중복·예약 키를 구분한다.
#[test]
fn allowed_function_keys_are_distinct_and_keep_the_palette_default()
{
    let mut accepted = 0;
    for palette in (0u8..=12).chain([u8::MAX])
    {
        for region in (0u8..=12).chain([u8::MAX])
        {
            for rename in (0u8..=12).chain([u8::MAX])
            {
                let keys = DesktopShortcuts { palette, region, rename };
                let result = keys.validate();
                if !matches!(palette, 0 | 2..=9) || !matches!(region, 2..=9) || !matches!(rename, 2..=9)
                {
                    assert!(matches!(result, Err(Error::Schema(_))), "{keys:?}");
                }
                else if palette == region || palette == rename || region == rename
                {
                    assert!(matches!(result, Err(Error::Conflict(_))), "{keys:?}");
                }
                else
                {
                    result.unwrap();
                    accepted += 1;
                }
            }
        }
    }
    assert_eq!(accepted, 392);
}

/// @brief 승인된 F8·F7·F4 설정에서 한 명령씩 복원할 때 다른 키와 키보드 안내를 유지한다.
#[test]
#[ignore = "시안 83의 키보드 설정 사본이 필요합니다."]
fn recorded_shortcuts_restore_individually_and_protect_the_saved_map()
{
    let source = PathBuf::from(std::env::var_os("TRACEWAVE_UI01_KEYS").unwrap()).join("앱 상태").join(FILE);
    let original = fs::read(&source).unwrap();
    assert_eq!(sha256(&original), "a1ea0abd063d3b143b0c72f4adb2e4677a21529bf2e8a98c31061aa7b7c5d2cf");
    let folder = tempfile::tempdir().unwrap();
    let settings = folder.path();
    let path = settings.join(FILE);
    fs::write(&path, &original).unwrap();
    let saved = DesktopPreferences::read(settings).unwrap();
    assert!(saved.keyboard_hints);
    assert_eq!(saved.shortcuts, DesktopShortcuts { palette: 8, region: 7, rename: 4 });
    let mut candidate = saved;
    candidate.shortcuts.region = 4;
    assert!(matches!(candidate.apply(settings, saved), Err(Error::Conflict(_))));
    assert_eq!(fs::read(&path).unwrap(), original);

    let defaults = DesktopShortcuts::default();
    let mut previous = saved;
    for shortcuts in [
        DesktopShortcuts { palette: defaults.palette, ..saved.shortcuts },
        DesktopShortcuts { rename: saved.shortcuts.rename, ..defaults },
        defaults,
        saved.shortcuts,
    ]
    {
        candidate = DesktopPreferences { shortcuts, ..saved };
        candidate.apply(settings, previous).unwrap();
        previous = DesktopPreferences::read(settings).unwrap();
        assert_eq!(previous, candidate);
    }
    assert_eq!(previous, saved);
    assert_eq!(fs::read(source).unwrap(), original);
}
