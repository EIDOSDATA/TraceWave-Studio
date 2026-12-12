//! @brief 설정 파일과 독립된 신규 진단 JSON만 저장하는지 확인한다.

use super::*;
use crate::runtime::PATHS_FILE;
use serde_json::Value;
use std::fs;
use std::io::ErrorKind;

mod recorded;

/// @brief 경로 미구성과 파일 부재를 구분하고 이전 실패와 저장 전 재검사의 응답을 바꾸지 않는다.
#[test]
fn previous_failure_cannot_be_replaced_by_a_later_check()
{
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let active = DesktopRuntimePaths::default();
    let mut candidate = active.clone();
    candidate.openems = Some(root.join("없는 작업자.exe"));
    let first = active.check();
    let second = candidate.check();
    let a = root.join("적용 경로.json");
    let b = root.join("저장 전 재검사.json");
    second.save_report(&b, &candidate, "candidate_save_check", "시험").unwrap();
    first.save_report(&a, &active, "active", "시험").unwrap();
    let raw = fs::read(&a).unwrap();
    let old: Value = serde_json::from_slice(&raw).unwrap();
    let new: Value = serde_json::from_slice(&fs::read(b).unwrap()).unwrap();
    assert_eq!(old["scope"], "active");
    assert_eq!(new["scope"], "candidate_save_check");
    assert_eq!(old["checked_at"], first.checked_at);
    assert_eq!(new["checked_at"], second.checked_at);
    assert!(old["openems"]["path"].is_null());
    assert_eq!(new["openems"]["path"], serde_json::to_value(&candidate.openems).unwrap());
    assert_ne!(old["openems"]["detail"], new["openems"]["detail"]);
    for report in [&old, &new]
    {
        assert_eq!(report["cad"]["probe"], "--probe");
        assert_eq!(report["openems"]["probe"], "--help");
        assert_eq!(report["openems"]["status"], "needs_attention");
        assert_eq!(report["physics_validation"], "not_assessed");
    }
    assert!(matches!(second.save_report(&a, &candidate, "candidate", "시험"),
        Err(Error::Io(error)) if error.kind() == ErrorKind::AlreadyExists));
    assert_eq!(fs::read(&a).unwrap(), raw);
    assert!(!root.join(PATHS_FILE).exists());
    assert!(matches!(first.save_report(Path::new("상대 경로.json"), &active, "active", "시험"),
        Err(Error::Schema(_))));
}

/// @brief 비유니코드 경로를 포함한 작업자 기록은 강제 종료나 대체 문자 없이 파일 생성 전에 거절한다.
#[cfg(any(windows, unix))]
#[test]
fn non_unicode_path_is_a_recoverable_error_before_export()
{
    use std::ffi::OsString;
    #[cfg(windows)]
    use std::os::windows::ffi::OsStringExt;
    #[cfg(unix)]
    use std::os::unix::ffi::OsStringExt;

    #[cfg(windows)]
    let bad = OsString::from_wide(&[0xd800]);
    #[cfg(unix)]
    let bad = OsString::from_vec(vec![0xff]);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join(bad);
    let target = folder.path().join("진단").join("경로 확인.json");
    for paths in [
        DesktopRuntimePaths { cad: Some(path.clone()), openems: None },
        DesktopRuntimePaths { cad: None, openems: Some(path) },
    ]
    {
        let check = paths.check();
        assert!(matches!(check.save_report(&target, &paths, "candidate", "시험"), Err(Error::Schema(_))));
        assert!(!target.parent().unwrap().exists());
    }
}
