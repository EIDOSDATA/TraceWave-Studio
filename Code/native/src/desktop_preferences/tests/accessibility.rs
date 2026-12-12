//! @brief 색상·초점·상태 기호와 조작 크기를 독립적으로 저장하고 단축키와 과거 설정을 보존한다.

use super::super::{DesktopPreferences, DesktopShortcuts, FILE};
use crate::{Error, canonical::sha256};
use std::fs;
use std::path::PathBuf;

/// @brief 다섯 설정의 모든 조합을 다시 읽고 사용자 지정 단축키가 바뀌지 않는지 확인한다.
#[test]
fn independent_display_preferences_retain_shortcuts()
{
    let folder = tempfile::tempdir().unwrap();
    let settings = folder.path();
    let shortcuts = DesktopShortcuts { palette: 8, region: 7, rename: 4 };
    let mut previous = DesktopPreferences::default();
    for mask in 0..32
    {
        let candidate = DesktopPreferences
        {
            larger_controls: mask & 1 != 0,
            keyboard_hints: mask & 2 != 0,
            strong_input_focus: mask & 4 != 0,
            use_studio_colors: mask & 8 != 0,
            hide_status_symbols: mask & 16 != 0,
            shortcuts,
        };
        candidate.apply(settings, previous).unwrap();
        previous = DesktopPreferences::read(settings).unwrap();
        assert_eq!(previous, candidate);
    }
}

/// @brief 오래된 설정은 같은 값으로 적용해도 누락 필드가 새로 생기지 않고 다른 창의 편집은 보호한다.
#[test]
fn unchanged_preferences_keep_old_bytes_but_still_check_for_concurrent_edits()
{
    let folder = tempfile::tempdir().unwrap();
    let settings = folder.path();
    let path = settings.join(FILE);
    let raw = br#"{ "schema":1, "preferences":{"use_studio_colors":true} }"#;
    fs::write(&path, raw).unwrap();
    let selected = DesktopPreferences::read(settings).unwrap();
    selected.apply(settings, selected).unwrap();
    assert_eq!(fs::read(&path).unwrap(), raw);
    let edited = DesktopPreferences { strong_input_focus: true, ..selected };
    edited.apply(settings, selected).unwrap();
    let current = fs::read(&path).unwrap();
    assert!(matches!(selected.apply(settings, selected), Err(Error::Conflict(_))));
    assert_eq!(fs::read(path).unwrap(), current);
}

/// @brief 승인 검수에서 사용한 두 색상 설정을 임시 사본에서만 교체하고 재시작 시 읽는 값을 대조한다.
#[test]
#[ignore = "시안 84의 접근성 및 색상 대조 설정이 필요합니다."]
fn recorded_accessibility_and_color_comparison_are_separate_profiles()
{
    let base = PathBuf::from(std::env::var_os("TRACEWAVE_UI01_ACCESSIBILITY").unwrap());
    let folder = tempfile::tempdir().unwrap();
    let settings = folder.path();
    let path = settings.join(FILE);
    let access = DesktopPreferences
    {
        larger_controls: true,
        strong_input_focus: true,
        hide_status_symbols: true,
        ..DesktopPreferences::default()
    };
    let studio = DesktopPreferences { use_studio_colors: true, ..DesktopPreferences::default() };
    for (relative, digest, expected, other) in [
        ("앱 상태", "17d238fb9e2e9b7a763af38e91891cb30b9c91a3abf1de1d9608bc7a4e8b3d11", access, studio),
        ("색상 검사 대조/앱 상태", "69aec19d47e645ade3bcb5ce745f01792dbff6a8efe2752384e267f92c8ecf51", studio, access),
    ]
    {
        let source = base.join(relative).join(FILE);
        let original = fs::read(&source).unwrap();
        assert_eq!(sha256(&original), digest);
        fs::write(&path, &original).unwrap();
        let selected = DesktopPreferences::read(settings).unwrap();
        assert_eq!(selected, expected);
        selected.apply(settings, selected).unwrap();
        assert_eq!(fs::read(&path).unwrap(), original);
        other.apply(settings, selected).unwrap();
        assert_eq!(DesktopPreferences::read(settings).unwrap(), other);
        expected.apply(settings, other).unwrap();
        assert_eq!(DesktopPreferences::read(settings).unwrap(), expected);
        assert_eq!(fs::read(source).unwrap(), original);
    }
}
