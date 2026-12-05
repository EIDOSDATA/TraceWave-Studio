//! @brief 네이티브 실행 파일을 명시 설정과 설치 위치에서 찾는다.

use std::{env,path::PathBuf};

/// @brief 본창과 공개 CLI에서 같은 위치의 OCCT 작업자를 찾는다.
pub fn native_cad_worker() -> Option<PathBuf>
{
    engine_path("TRACEWAVE_CAD_WORKER","cad","tracewave-cad-worker")
}

/// @brief 설치한 openEMS 실행 파일이나 명시 실행 경로를 찾는다.
pub fn native_openems() -> Option<PathBuf>
{
    engine_path("TRACEWAVE_OPENEMS","openems","openEMS")
}

fn engine_path(variable: &str, directory: &str, stem: &str) -> Option<PathBuf>
{
    if let Some(path) = env::var_os(variable)
    {
        return Some(path.into());
    }
    let executable = env::current_exe().ok()?;
    let name = format!("{stem}{}",env::consts::EXE_SUFFIX);
    let sibling = executable.with_file_name(&name);
    if sibling.is_file()
    {
        return Some(sibling);
    }
    let installed = executable.parent()?.parent()?.join(directory).join(name);
    installed.is_file().then_some(installed)
}
