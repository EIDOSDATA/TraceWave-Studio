//! @brief 구형 최근 목록에서 원래 저장 개정을 확인한 뒤에만 같은 경로의 새 개정을 표시한다.

use super::*;
use crate::MoveRequest;
use serde_json::{Value, json};
use std::fs;

const INITIAL: &[u8] = include_bytes!("../../../tests/fixtures/initial.json");

/// @brief 프로젝트 식별자를 기록하기 전의 최근 목록을 만든다.
fn remember_legacy(settings: &Path, path: &Path) -> Result<Vec<u8>>
{
    DesktopRecentProject::remember(settings, path)?;
    let mut entries = read_recent(settings)?;
    entries[0].project_id = None;
    let raw = serde_json::to_vec(&entries)?;
    fs::write(settings.join(RECENT_FILE), &raw)?;
    Ok(raw)
}

/// @brief 원래 폴더가 비어 있지 않아도 같은 이름의 다른 설계로 교체되면 이전 개정을 보존한다.
#[test]
fn legacy_path_replacement_preserves_relocation_target() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let settings = root.path().join("설정");
    let path = root.path().join("이전 위치");
    let moved = root.path().join("옮긴 위치");
    let mut document: Value = serde_json::from_slice(INITIAL)?;
    let project = Project::create(&path, &document)?;
    let saved = project.saved_revision();
    drop(project);
    let raw = remember_legacy(&settings, &path)?;
    fs::rename(&path, &moved)?;
    document["project_id"] = json!(Uuid::new_v4());
    document["revision_id"] = json!(Uuid::new_v4());
    drop(Project::create(&path, &document)?);

    let entry = DesktopRecentProject::load(&settings)?.remove(0);
    assert!(matches!(entry.status, DesktopRecentStatus::Missing));
    assert_eq!(entry.saved_revision, saved);
    assert!(matches!(entry.open_relocated(&path), Err(Error::Conflict(_))));
    assert_eq!(entry.open_relocated(&moved)?.saved_revision(), saved);
    assert_eq!(fs::read(settings.join(RECENT_FILE))?, raw);
    Ok(())
}

/// @brief 정상 저장은 새 개정을 표시하고 이전 개정의 원문이 손상되면 자동 연결을 중단한다.
#[test]
fn legacy_path_accepts_verified_save_progression() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let settings = root.path().join("설정");
    let path = root.path().join("저장본");
    drop(Project::create(&path, &serde_json::from_slice(INITIAL)?)?);
    let raw = remember_legacy(&settings, &path)?;
    let entry = DesktopRecentProject::load(&settings)?.remove(0);
    assert!(matches!(entry.status, DesktopRecentStatus::Available));
    let mut project = entry.open_relocated(&path)?;
    let saved = project.saved_revision();
    assert_eq!(entry.saved_revision, saved);
    let change = project.move_conductor(&MoveRequest {
        request_key: Uuid::new_v4(), command_id: Uuid::new_v4(), expected_revision: saved,
        geometry_id: Uuid::from_u128(3), dx_mm: 1.0, dy_mm: 0.0,
    })?;
    project.save(change.new_revision)?;
    drop(project);
    let advanced = DesktopRecentProject::load(&settings)?.remove(0);
    assert!(matches!(advanced.status, DesktopRecentStatus::Available));
    assert_eq!(advanced.saved_revision, change.new_revision);
    assert_eq!(advanced.open_relocated(&path)?.saved_revision(), change.new_revision);

    fs::write(path.join("revisions").join(saved.to_string()).join("project.json"), b"{}")?;
    let invalid = DesktopRecentProject::load(&settings)?.remove(0);
    assert!(matches!(invalid.status, DesktopRecentStatus::Invalid));
    assert_eq!(invalid.saved_revision, saved);
    assert!(matches!(invalid.open_relocated(&path), Err(Error::Integrity(_))));
    assert_eq!(fs::read(settings.join(RECENT_FILE))?, raw);
    Ok(())
}

/// @brief 명시 소유자가 다르면 저장 개정 식별자가 일치해도 다른 프로젝트다.
#[test]
fn explicit_owner_precedes_matching_revision() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let settings = root.path().join("설정");
    let path = root.path().join("같은 경로");
    let mut document: Value = serde_json::from_slice(INITIAL)?;
    drop(Project::create(&path, &document)?);
    DesktopRecentProject::remember(&settings, &path)?;
    fs::rename(&path, root.path().join("원래 설계"))?;
    document["project_id"] = json!(Uuid::new_v4());
    drop(Project::create(&path, &document)?);
    let entry = DesktopRecentProject::load(&settings)?.remove(0);
    assert!(matches!(entry.status, DesktopRecentStatus::Missing));
    assert!(matches!(entry.open_relocated(&path), Err(Error::Conflict(_))));
    Ok(())
}
