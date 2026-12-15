//! @brief 작업자 설정이 재시작 뒤에도 열리고 실패한 후보가 저장값을 바꾸지 않는지 확인한다.

use super::{BYTE_LIMIT, CoreResult, DesktopRuntimePaths, Error, PATHS_SCHEMA, StoredPaths};
use crate::runtime::PATHS_FILE;
use std::fs;

#[cfg(windows)]
mod recorded;

/// @brief 두 경로와 한글을 합친 JSON이 64 KiB면 다시 열리고 1바이트 초과하면 직전 설정을 보존한다.
#[test]
fn accepts_exact_json_limit_and_preserves_the_previous_file() -> CoreResult<()>
{
    let root = tempfile::tempdir()?;
    let settings = root.path();
    let mut candidate = DesktopRuntimePaths
    {
        cad: Some(settings.join("한글".repeat(6_000))),
        openems: Some(settings.join("해석".repeat(3_000))),
    };
    let base = serde_json::to_vec(&StoredPaths { schema: PATHS_SCHEMA, paths: candidate.clone() })?;
    let padding = "a".repeat(BYTE_LIMIT as usize - base.len());
    candidate.cad.as_mut().unwrap().as_mut_os_string().push(padding);
    candidate.save(settings, &DesktopRuntimePaths::default())?;
    let bytes = fs::read(settings.join(PATHS_FILE))?;
    assert_eq!(bytes.len(), 65_536);
    let saved = DesktopRuntimePaths::read_saved(settings)?;
    assert!(saved == candidate);
    candidate.openems.as_mut().unwrap().as_mut_os_string().push("x");
    assert!(matches!(candidate.save(settings, &saved), Err(Error::Resource(_))));
    assert_eq!(fs::read(settings.join(PATHS_FILE))?, bytes);
    assert!(DesktopRuntimePaths::read_saved(settings)? == saved);
    Ok(())
}

/// @brief 널 문자가 든 새 경로를 거절하고 구버전에서 기록한 경로는 열어 수정할 수 있다.
#[test]
fn rejects_nul_in_either_candidate_but_allows_repair_of_old_settings() -> CoreResult<()>
{
    let root = tempfile::tempdir()?;
    let settings = root.path();
    let saved = DesktopRuntimePaths
    {
        cad: Some(settings.join("작업자.exe")),
        openems: Some(settings.join("해석.exe")),
    };
    saved.save(settings, &DesktopRuntimePaths::default())?;
    let bytes = fs::read(settings.join(PATHS_FILE))?;
    let invalid = settings.join("잘못된\0경로.exe");
    for candidate in [
        DesktopRuntimePaths { cad: Some(invalid.clone()), ..saved.clone() },
        DesktopRuntimePaths { openems: Some(invalid), ..saved.clone() },
    ]
    {
        assert!(matches!(candidate.save(settings, &saved), Err(Error::Schema(_))));
        assert_eq!(fs::read(settings.join(PATHS_FILE))?, bytes);
        let legacy = StoredPaths { schema: PATHS_SCHEMA, paths: candidate.clone() };
        fs::write(settings.join(PATHS_FILE), serde_json::to_vec(&legacy)?)?;
        let previous = DesktopRuntimePaths::read_saved(settings)?;
        assert!(previous == candidate);
        saved.save(settings, &previous)?;
        assert_eq!(fs::read(settings.join(PATHS_FILE))?, bytes);
    }
    Ok(())
}

/// @brief 잠금 해제 후 재시도와 다른 창이 저장한 경로의 보호를 서로 다른 결과로 전달한다.
#[test]
fn concurrent_write_is_distinct_from_a_busy_lock() -> CoreResult<()>
{
    let root = tempfile::tempdir()?;
    let settings = root.path();
    let prior = DesktopRuntimePaths::default();
    let first = DesktopRuntimePaths { cad: Some(settings.join("첫째.exe")), openems: None };
    let second = DesktopRuntimePaths { cad: None, openems: Some(settings.join("둘째.exe")) };
    let guard = crate::settings_lock::acquire(settings, crate::runtime::PATHS_LOCK)?;
    assert!(matches!(first.save_if_unchanged(settings, &prior), Err(Error::Conflict(_))));
    assert!(!settings.join(PATHS_FILE).exists());
    drop(guard);
    assert!(first.save_if_unchanged(settings, &prior)?);
    let bytes = fs::read(settings.join(PATHS_FILE))?;
    assert!(!second.save_if_unchanged(settings, &prior)?);
    assert!(matches!(second.save(settings, &prior), Err(Error::Conflict(_))));
    assert_eq!(fs::read(settings.join(PATHS_FILE))?, bytes);
    assert!(DesktopRuntimePaths::read_saved(settings)? == first);
    assert!(second.save_if_unchanged(settings, &first)?);
    assert!(DesktopRuntimePaths::read_saved(settings)? == second);
    Ok(())
}

/// @brief 손상된 저장 원문은 자동 검색이나 다른 창의 정상 선택으로 해석하지 않는다.
#[test]
fn invalid_stored_paths_are_not_reported_as_an_external_selection() -> CoreResult<()>
{
    let root = tempfile::tempdir()?;
    let settings = root.path();
    let file = settings.join(PATHS_FILE);
    fs::write(&file, b"{")?;
    let draft = DesktopRuntimePaths { cad: Some(settings.join("후보.exe")), openems: None };
    assert!(matches!(draft.save_if_unchanged(settings, &DesktopRuntimePaths::default()), Err(Error::Json(_))));
    assert_eq!(fs::read(file)?, b"{");
    Ok(())
}
