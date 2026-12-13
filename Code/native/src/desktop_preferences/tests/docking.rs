//! @brief 기존 설정 파일과 화면·키보드·색상 값을 유지하면서 배치만 변경하는 계약을 확인한다.

use super::super::{DesktopDocking, DesktopPreferences, Error, FILE};
use std::fs;

/// @brief 설계와 결과의 패널 위치 및 요약을 따로 기억하고 공유를 풀면 원래 값이 돌아온다.
#[test]
fn shared_layout_does_not_replace_the_results_choice()
{
    for mask in 0..16
    {
        let mut layout = DesktopDocking
        {
            shared: false,
            design_reversed: mask & 1 != 0,
            design_summary_hidden: mask & 2 != 0,
            results_reversed: mask & 4 != 0,
            results_summary_hidden: mask & 8 != 0,
        };
        assert_eq!(layout.reverse_results(), layout.results_reversed);
        assert_eq!(layout.hide_results_summary(), layout.results_summary_hidden);
        let prior = layout;
        layout.shared = true;
        assert_eq!(layout.reverse_results(), layout.design_reversed);
        assert_eq!(layout.hide_results_summary(), layout.design_summary_hidden);
        layout.shared = false;
        assert_eq!(layout, prior);
    }
}

/// @brief 배치만 저장하고 초기화할 때 과거 표시값과 단축키 및 동시 편집자의 최근 선택을 지킨다.
#[test]
fn updates_keep_existing_values_and_detect_a_stale_layout()
{
    let folder = tempfile::tempdir().unwrap();
    let settings = folder.path();
    let path = settings.join(FILE);
    let raw = br#"{ "schema":1, "preferences":{"keyboard_hints":true,"strong_input_focus":true} }"#;
    fs::write(&path, raw).unwrap();
    let (display, first) = DesktopPreferences::read_with_docking(settings).unwrap();
    assert_eq!(first, DesktopDocking::default());
    display.apply_with_docking(settings, display, first, first).unwrap();
    assert_eq!(fs::read(&path).unwrap(), raw);
    let changed = DesktopDocking { design_reversed: true, results_summary_hidden: true, ..first };
    display.apply_with_docking(settings, display, changed, first).unwrap();
    assert_eq!(DesktopPreferences::read_with_docking(settings).unwrap(), (display, changed));
    let before = fs::read(&path).unwrap();
    assert!(matches!(display.apply_with_docking(settings, display, first, first), Err(Error::Conflict(_))));
    assert_eq!(fs::read(&path).unwrap(), before);
    let larger = DesktopPreferences { larger_controls: true, ..display };
    larger.apply(settings, display).unwrap();
    assert_eq!(DesktopPreferences::read_with_docking(settings).unwrap(), (larger, changed));
    larger.apply_with_docking(settings, larger, first, changed).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(value.get("docking").is_none());
    assert_eq!(DesktopPreferences::read_with_docking(settings).unwrap(), (larger, first));
}

/// @brief 알 수 없는 배치와 잘못된 자료형은 전체 설정을 덮어쓰지 않고 거절한다.
#[test]
fn invalid_layout_cannot_be_overwritten()
{
    let folder = tempfile::tempdir().unwrap();
    let settings = folder.path();
    let path = settings.join(FILE);
    let display = DesktopPreferences::default();
    for raw in [
        br#"{"schema":1,"preferences":{},"docking":{"unknown":true}}"#.as_slice(),
        br#"{"schema":1,"preferences":{},"docking":{"shared":2}}"#.as_slice(),
        br#"{"schema":1,"preferences":{},"docking":{"shared":false,"shared":true}}"#.as_slice(),
    ]
    {
        fs::write(&path, raw).unwrap();
        assert!(DesktopPreferences::read_with_docking(settings).is_err());
        assert!(display.apply(settings, display).is_err());
        assert_eq!(fs::read(&path).unwrap(), raw);
    }
}
