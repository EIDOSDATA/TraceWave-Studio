//! @brief 시안 81의 실제 작업자 경로를 별도 프로세스에서 다시 열어 미적용 후보와 구별한다.

use super::{CoreResult, DesktopRuntimePaths, PATHS_FILE};
use crate::canonical::sha256;
use crate::{native_cad_worker, native_openems};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

const CHILD_SETTINGS: &str = "TRACEWAVE_UI23_PATHS_CHILD_SETTINGS";
const SETTINGS_HASH: &str = "11e48b7e6262b00be5e93d4712f90c008c7d6658ed53e943acadd39e669a206e";

/// @brief 원본 설정과 당시 프로젝트 두 개, 보존 STEP의 내용을 쓰기 없이 대조한다.
fn assert_recorded_files(base: &Path) -> CoreResult<()>
{
    for (name, expected) in [
        ("앱 상태/studio-runtime-paths.json", SETTINGS_HASH),
        ("Rust/state.json", "9bedd0c63ea180530c3e26a6f083b5e42e2f3750453cb1a2190bd87fcc4754fb"),
        ("STEP Rust/state.json", "d68aaeb2bfb4aaa4eb1451733bbe28d56b4aada68490ec5a322536d70f0800a5"),
        ("STEP Rust/projects/STEP Rust/artifacts/289f1a5d-2793-4601-bf37-ce4ce54cf2fa/model.step",
            "075fc21a6d035ea9a3ae2f7b9e1454ef469a4513458e5b26495231b4874611ed"),
    ]
    {
        assert_eq!(sha256(&fs::read(base.join(name))?), expected, "{name}");
    }
    Ok(())
}

/// @brief 본창과 CAD 및 해석 작업이 실제로 조회하는 두 경로를 함께 확인한다.
fn assert_active(paths: &DesktopRuntimePaths)
{
    assert!(DesktopRuntimePaths::read() == *paths);
    assert_eq!(native_cad_worker(), paths.cad);
    assert_eq!(native_openems(), paths.openems);
}

/// @brief 전역 설정을 공유하지 않는 자식 프로세스에서만 검사하고 새 작업에 경로를 적용한다.
fn after_restart(settings: &Path) -> CoreResult<()>
{
    let fallback = DesktopRuntimePaths
    {
        cad: Some(settings.join("없는 CAD.exe")),
        openems: Some(settings.join("없는 openEMS.exe")),
    };
    assert_active(&fallback);
    assert!(DesktopRuntimePaths::desktop_selection() == DesktopRuntimePaths::default());
    let file = settings.join(PATHS_FILE);
    assert_eq!(sha256(&fs::read(&file)?), SETTINGS_HASH);
    let saved = DesktopRuntimePaths::read_saved(settings)?;
    assert_eq!(sha256(&fs::read(saved.cad.as_ref().unwrap())?),
        "04492517d2e6f2df36a43e45af4b0509fa9a4f0bb14c7049a948259f3f534167");
    assert_eq!(sha256(&fs::read(saved.openems.as_ref().unwrap())?),
        "90944e794b9656681bc4d529cfa4bae6b10663bdf501f0198821dbb1fb185e54");
    let checked = saved.resolve().check();
    assert_eq!(checked.cad.unwrap(), "OCCT 7.9.3 · 임시 형상 유효");
    assert_eq!(checked.openems.unwrap(), "openEMS 0.37.0 · CSXCAD 0.7.0");
    let scratch = tempfile::tempdir()?;
    saved.save(scratch.path(), &DesktopRuntimePaths::default())?;
    assert_active(&fallback);
    saved.clone().apply_to_desktop();
    assert!(DesktopRuntimePaths::desktop_selection() == saved);
    assert_active(&saved);

    let invalid = DesktopRuntimePaths { cad: Some(file.clone()), openems: None };
    let rejected = invalid.resolve().check();
    assert!(rejected.cad.is_err());
    assert!(rejected.openems.is_err());
    assert_active(&saved);
    assert_eq!(sha256(&fs::read(file)?), SETTINGS_HASH);

    let automatic_cad = DesktopRuntimePaths { cad: None, openems: saved.openems.clone() };
    automatic_cad.save(scratch.path(), &saved)?;
    assert_active(&saved);
    let reopened = DesktopRuntimePaths::read_saved(scratch.path())?;
    assert!(reopened == automatic_cad);
    reopened.apply_to_desktop();
    assert!(DesktopRuntimePaths::desktop_selection() == automatic_cad);
    assert_active(&DesktopRuntimePaths { cad: fallback.cad, openems: saved.openems });
    Ok(())
}

/// @brief 임시 폴더에 실제 설정을 저장하고 두 환경 변수를 없는 파일로 지정해 검수본을 재시작한다.
#[test]
#[ignore = "TRACEWAVE_UI23_PATHS에 시안 81 작업자 경로 검수본과 당시의 실행 파일이 필요하다."]
fn restarts_recorded_ui23_paths_without_applying_candidates() -> CoreResult<()>
{
    if let Some(settings) = env::var_os(CHILD_SETTINGS)
    {
        after_restart(Path::new(&settings))?;
        println!("UI23 경로 재시작 검증 완료");
        return Ok(());
    }
    let base = PathBuf::from(env::var_os("TRACEWAVE_UI23_PATHS").unwrap());
    assert_recorded_files(&base)?;
    let source = DesktopRuntimePaths::read_saved(&base.join("앱 상태"))?;
    let sandbox = tempfile::tempdir()?;
    let settings = sandbox.path().join("사용자 상태");
    source.save(&settings, &DesktopRuntimePaths::default())?;
    let output = Command::new(env::current_exe()?)
        .args(["--ignored", "--nocapture", "restarts_recorded_ui23_paths_without_applying_candidates"])
        .env(CHILD_SETTINGS, &settings)
        .env("TRACEWAVE_CAD_WORKER", settings.join("없는 CAD.exe"))
        .env("TRACEWAVE_OPENEMS", settings.join("없는 openEMS.exe"))
        .output()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
    assert!(stdout.contains("UI23 경로 재시작 검증 완료"), "{stdout}");
    assert_eq!(sha256(&fs::read(settings.join(PATHS_FILE))?), SETTINGS_HASH);
    assert_recorded_files(&base)?;
    Ok(())
}
