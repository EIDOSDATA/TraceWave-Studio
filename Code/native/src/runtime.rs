//! @brief 네이티브 실행 파일을 명시 설정과 설치 위치에서 찾는다.

use crate::native_process::WorkerProcess;
use crate::project::read_limited;
use crate::solver::{CSXCAD_VERSION, OPENEMS_VERSION};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs, io, thread};

const PROBE_DURATION: Duration = Duration::from_secs(5);
const PROBE_OUTPUT_LIMIT: u64 = 32 * 1024;

/// @brief 실제 작업과 같은 규칙으로 선택된 데스크톱 작업자 경로다.
pub struct DesktopRuntimePaths
{
    pub cad: Option<PathBuf>,
    pub openems: Option<PathBuf>,
}

/// @brief 프로젝트에 기록을 만들지 않고 확인한 작업자 응답이다.
pub struct DesktopRuntimeCheck
{
    pub cad: Result<String,String>,
    pub openems: Result<String,String>,
    pub checked_at: String,
}

impl DesktopRuntimePaths
{
    /// @brief 명시 환경 변수와 배포 위치를 실제 작업과 같은 순서로 읽는다.
    pub fn read() -> Self
    {
        Self {cad:native_cad_worker(), openems:native_openems()}
    }

    /// @brief CAD는 임시 OCCT 형상, openEMS는 정상 종료한 도움말과 연결 라이브러리 응답을 확인한다.
    pub fn check(&self) -> DesktopRuntimeCheck
    {
        let cad = probe(self.cad.as_deref(), "--probe").and_then(cad_version);
        let openems = probe(self.openems.as_deref(), "--help").and_then(openems_versions);
        let checked_at = time::OffsetDateTime::now_utc().format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_else(|_| "UTC 기록 실패".to_owned());
        DesktopRuntimeCheck {cad, openems, checked_at}
    }
}

impl DesktopRuntimeCheck
{
    /// @brief 실행 중인 Rust 기록자의 패키지 버전을 반환한다.
    pub fn core_version() -> &'static str
    {
        env!("CARGO_PKG_VERSION")
    }
}

/// @brief 파일과 프로세스 수명을 제한하고 실제 종료 코드와 응답을 읽는다.
fn probe(path: Option<&Path>, argument: &str) -> Result<Vec<u8>,String>
{
    let path = path.ok_or_else(|| "실행 경로를 구성하십시오.".to_owned())?;
    let executable = path.canonicalize().map_err(|error| format!("실행 파일을 찾을 수 없습니다. {error}"))?;
    if !executable.is_file()
    {
        return Err("구성 경로에서 실행 파일을 찾을 수 없습니다.".to_owned());
    }
    probe_output(&executable, argument).map_err(|error| error.to_string())
}

fn probe_output(executable: &Path, argument: &str) -> crate::Result<Vec<u8>>
{
    let scratch = tempfile::tempdir()?;
    let log = scratch.path().join("response.txt");
    let response = fs::File::create(&log)?;
    let error_log = response.try_clone()?;
    let mut command = Command::new(executable);
    command.arg(argument).current_dir(scratch.path()).stdin(Stdio::null()).stdout(response).stderr(error_log);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = WorkerProcess::spawn(&mut command)?;
    let started = Instant::now();
    loop
    {
        if let Some(status) = child.try_wait()?
        {
            if !status.success()
            {
                return Err(io::Error::other(format!("작업자가 연결 검사에 실패했습니다. {status}")).into());
            }
            return read_limited(&log, PROBE_OUTPUT_LIMIT);
        }
        if started.elapsed() >= PROBE_DURATION || fs::metadata(&log)?.len() > PROBE_OUTPUT_LIMIT
        {
            child.stop()?;
            return Err(io::Error::other("작업자의 연결 검사 시간 또는 응답 크기 한도를 초과했습니다.").into());
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn cad_version(response: Vec<u8>) -> Result<String,String>
{
    let data: Value = serde_json::from_slice(&response).map_err(|_| "OCCT 연결 응답을 해석할 수 없습니다.".to_owned())?;
    if data["probe"] == "tracewave.cad.probe/1" && let Some(version) = data["occt"].as_str().filter(|text| !text.is_empty())
    {
        return Ok(format!("OCCT {version} · 임시 형상 유효"));
    }
    Err("OCCT 연결 응답에서 검사 ID 또는 버전을 찾을 수 없습니다.".to_owned())
}

fn openems_versions(response: Vec<u8>) -> Result<String,String>
{
    let output = String::from_utf8_lossy(&response);
    let engine = output.lines().filter_map(|line| line.trim().strip_prefix("| openEMS "))
        .find_map(|line| line.split_once(" -- version v").map(|(_,version)| version.trim()));
    let csx = output.lines().find_map(|line| line.trim().strip_prefix("CSXCAD -- Version: v"));
    let (Some(engine), Some(csx)) = (engine, csx.map(str::trim)) else
    {
        return Err("openEMS 응답에서 openEMS 또는 CSXCAD 버전을 찾을 수 없습니다.".to_owned());
    };
    let versions = format!("openEMS {engine} · CSXCAD {csx}");
    if engine != OPENEMS_VERSION || csx != CSXCAD_VERSION
    {
        return Err(format!("{versions} · 지원 조합 openEMS {OPENEMS_VERSION} / CSXCAD {CSXCAD_VERSION}을 구성하십시오."));
    }
    Ok(versions)
}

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

#[cfg(test)]
mod tests
{
    use super::{cad_version, openems_versions};

    /// @brief 실행 파일이 있어도 실제 응답 버전과 프로토콜이 다르면 연결을 확인하지 않는다.
    #[test]
    fn checks_actual_worker_identity()
    {
        assert_eq!(cad_version(br#"{"probe":"tracewave.cad.probe/1","occt":"7.9.3"}"#.to_vec()).unwrap(),
            "OCCT 7.9.3 · 임시 형상 유효");
        assert!(cad_version(br#"{"probe":"tracewave.cad.probe/0","occt":"7.9.3"}"#.to_vec()).is_err());
        let valid = b" | openEMS 64bit -- version v0.37.0\r\n\t\tCSXCAD -- Version: v0.7.0\r\n";
        assert_eq!(openems_versions(valid.to_vec()).unwrap(), "openEMS 0.37.0 · CSXCAD 0.7.0");
        for invalid in [
            " | openEMS 64bit -- version v0.37.0",
            " | openEMS 64bit -- version v0.37.0\nCSXCAD -- Version: v0.6.0",
        ]
        {
            assert!(openems_versions(invalid.as_bytes().to_vec()).is_err(), "{invalid}");
        }
    }
}
