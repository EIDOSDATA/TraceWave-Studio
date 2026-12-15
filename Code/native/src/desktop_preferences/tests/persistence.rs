//! @brief 이전 설정의 표시값과 저장 경합 시 사용자 원본 및 재시도 동작을 확인한다.

use super::super::{DesktopPreferences, Error, FILE, LOCK};
use crate::canonical::sha256;
use std::fs::{self, OpenOptions};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const LARGE: &[u8] = br#"{"schema":1,"preferences":{"larger_controls":true,"keyboard_hints":true,"strong_input_focus":true}}"#;
const DEFAULT: &[u8] = br#"{"schema":1,"preferences":{"larger_controls":false,"keyboard_hints":false,"strong_input_focus":false}}"#;

/// @brief 436의 적용·복원 파일을 읽을 때는 원문을 고치지 않고 이후 저장한 값만 재시작에 반영한다.
#[test]
fn approved_preferences_restore_three_options_without_rewriting_on_read()
{
    assert_eq!(sha256(LARGE), "4721f054e07cb685c10351e926cf407ced534b66d92e6f7ff91d233e4dee4e23");
    assert_eq!(sha256(DEFAULT), "6ceddde844095e33f42fab526a8ed1539172a8df4e07b28e0330a1d18a1b18a4");
    let folder = tempfile::tempdir().unwrap();
    let settings = folder.path().join("사용자 환경");
    let file = settings.join(FILE);
    let defaults = DesktopPreferences::default();
    let larger = DesktopPreferences
    {
        larger_controls: true,
        keyboard_hints: true,
        strong_input_focus: true,
        ..defaults
    };
    assert_eq!(DesktopPreferences::read(&settings).unwrap(), defaults);
    assert!(!settings.exists());
    fs::create_dir(&settings).unwrap();
    for (raw, saved, next) in [(LARGE, larger, defaults), (DEFAULT, defaults, larger)]
    {
        fs::write(&file, raw).unwrap();
        assert_eq!(DesktopPreferences::read(&settings).unwrap(), saved);
        assert_eq!(fs::read(&file).unwrap(), raw);
        next.apply(&settings, saved).unwrap();
        assert_eq!(DesktopPreferences::read(&settings).unwrap(), next);
    }
}

/// @brief 다른 기록자가 잠금을 유지해도 설정 창이 저장 대기에서 벗어나고 같은 초안을 다시 적용할 수 있다.
#[test]
fn competing_writer_returns_conflict_before_unlock_and_allows_retry()
{
    let folder = tempfile::tempdir().unwrap();
    let settings = folder.path();
    let file = settings.join(FILE);
    fs::write(&file, DEFAULT).unwrap();
    let saved = DesktopPreferences::read(settings).unwrap();
    let draft = DesktopPreferences { strong_input_focus: true, ..saved };
    let guard = OpenOptions::new().read(true).write(true).create_new(true).open(settings.join(LOCK)).unwrap();
    guard.try_lock().unwrap();
    let result = thread::scope(|scope|
    {
        let (sender, receiver) = mpsc::channel();
        scope.spawn(move ||
        {
            let _ = sender.send(draft.apply(settings, saved));
        });
        let outcome = receiver.recv_timeout(Duration::from_secs(5));
        drop(guard);
        outcome
    });
    assert!(matches!(result.unwrap(), Err(Error::Conflict(_))));
    assert_eq!(fs::read(&file).unwrap(), DEFAULT);
    draft.apply(settings, saved).unwrap();
    assert_eq!(DesktopPreferences::read(settings).unwrap(), draft);
}

/// @brief 손상되거나 더 새로운 형식인 설정은 기본값으로 덮어쓰지 않는다.
#[test]
fn unreadable_preferences_remain_unchanged_after_an_apply_attempt()
{
    let folder = tempfile::tempdir().unwrap();
    let settings = folder.path();
    let file = settings.join(FILE);
    let defaults = DesktopPreferences::default();
    let draft = DesktopPreferences { keyboard_hints: true, ..defaults };
    let mut oversized = DEFAULT.to_vec();
    oversized.resize(4097, b' ');
    for raw in [
        br#"{"schema":2,"preferences":{}}"#.as_slice(),
        br#"{"schema":1,"preferences":{"unknown_setting":true}}"#.as_slice(),
        br#"{"schema":1,"preferences":{"keyboard_hints":true,"keyboard_hints":false}}"#.as_slice(),
        &DEFAULT[..DEFAULT.len() - 1],
        oversized.as_slice(),
    ]
    {
        fs::write(&file, raw).unwrap();
        assert!(DesktopPreferences::read(settings).is_err());
        assert!(draft.apply(settings, defaults).is_err());
        assert_eq!(fs::read(&file).unwrap(), raw);
    }
}

/// @brief 다른 창의 단축키와 배치가 하나라도 다르면 원문을 보존하고 둘 다 복원한 뒤에만 재시도한다.
#[test]
fn external_shortcuts_and_hidden_layout_keep_the_original_baseline()
{
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let (mut applied, mut layout) = DesktopPreferences::read_with_docking(path).unwrap();
    applied.shortcuts.rename = 4;
    layout.shared = true;
    applied.apply_with_docking(path, DesktopPreferences::default(), layout, Default::default()).unwrap();
    let mut draft = applied;
    draft.shortcuts.rename = 5;
    let mut other = applied;
    other.shortcuts.rename = 9;
    let mut hidden = layout;
    hidden.results_reversed = !layout.results_reversed;
    for (preferences, placement) in [(other, layout), (applied, hidden)]
    {
        preferences.apply_with_docking(path, applied, placement, layout).unwrap();
        let before = fs::read(path.join(FILE)).unwrap();
        assert!(!draft.apply_with_docking_if_unchanged(path, applied, layout, layout).unwrap());
        assert!(matches!(draft.apply_with_docking(path, applied, layout, layout), Err(Error::Conflict(_))));
        assert_eq!(fs::read(path.join(FILE)).unwrap(), before);
        applied.apply_with_docking(path, preferences, layout, placement).unwrap();
    }
    assert!(draft.apply_with_docking_if_unchanged(path, applied, layout, layout).unwrap());
    assert!(DesktopPreferences::read_with_docking(path).unwrap() == (draft, layout));
}

/// @brief 잠금 점유는 외부 변경으로 확정하지 않는다. 잠금을 푼 직후 같은 설정으로 저장한다.
#[test]
fn temporary_lock_is_not_a_changed_baseline()
{
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let (saved, layout) = DesktopPreferences::read_with_docking(path).unwrap();
    let draft = DesktopPreferences { keyboard_hints: true, ..saved };
    let guard = OpenOptions::new().read(true).write(true).create_new(true).open(path.join(LOCK)).unwrap();
    guard.try_lock().unwrap();
    assert!(matches!(draft.apply_with_docking_if_unchanged(path, saved, layout, layout), Err(Error::Conflict(_))));
    assert!(!path.join(FILE).exists());
    drop(guard);
    assert!(draft.apply_with_docking_if_unchanged(path, saved, layout, layout).unwrap());
    assert_eq!(DesktopPreferences::read(path).unwrap(), draft);
}
