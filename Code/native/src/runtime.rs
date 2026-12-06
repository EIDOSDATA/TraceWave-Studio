//! @brief 네이티브 실행 파일을 명시 설정과 설치 위치에서 찾는다.

use crate::native_process::WorkerProcess;
use crate::project::{read_limited, write_atomic_state, write_immutable};
use crate::solver::{CSXCAD_VERSION, OPENEMS_VERSION};
use crate::{Error, Result as CoreResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{PoisonError, RwLock};
use std::time::{Duration, Instant};
use std::{env, fs, io, thread};

const PROBE_DURATION: Duration = Duration::from_secs(5);
const PROBE_OUTPUT_LIMIT: u64 = 32 * 1024;
const PATHS_FILE: &str = "studio-runtime-paths.json";
const PATHS_LOCK: &str = "studio-runtime-paths.lock";
const PATHS_SCHEMA: u16 = 1;
static DESKTOP_PATHS: RwLock<DesktopRuntimePaths> = RwLock::new(DesktopRuntimePaths {cad:None,openems:None});

/// @brief 데스크톱에서 선택하거나 실제 작업과 같은 규칙으로 해석한 작업자 경로다.
#[derive(Clone, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DesktopRuntimePaths
{
    pub cad: Option<PathBuf>,
    pub openems: Option<PathBuf>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct StoredPaths
{
    schema: u16,
    paths: DesktopRuntimePaths,
}

/// @brief 프로젝트에 기록을 만들지 않고 확인한 작업자 응답이다.
#[derive(Clone)]
pub struct DesktopRuntimeCheck
{
    pub cad: Result<String,String>,
    pub openems: Result<String,String>,
    pub checked_at: String,
}

impl DesktopRuntimePaths
{
    /// @brief 현재 프로세스가 사용하는 작업자 경로를 읽는다.
    pub fn read() -> Self
    {
        DESKTOP_PATHS.read().unwrap_or_else(PoisonError::into_inner).resolve()
    }

    /// @brief 선택 경로, 환경 변수, 배포 폴더 순서로 데스크톱 실행 경로를 정한다.
    pub fn resolve(&self) -> Self
    {
        Self {cad:self.cad.clone().or_else(default_cad),openems:self.openems.clone().or_else(default_openems)}
    }

    /// @brief 확인하고 저장한 경로를 이 데스크톱 프로세스의 새 작업에 적용한다.
    pub fn apply_to_desktop(self)
    {
        *DESKTOP_PATHS.write().unwrap_or_else(PoisonError::into_inner) = self;
    }

    /// @brief 프로젝트 바깥의 사용자 설정을 읽고 처음 실행 시 자동 검색을 사용한다.
    pub fn read_saved(settings: &Path) -> CoreResult<Self>
    {
        let bytes = match read_limited(&settings.join(PATHS_FILE), 64 * 1024)
        {
            Ok(bytes) => bytes,
            Err(Error::Io(error)) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let stored: StoredPaths = serde_json::from_slice(&bytes)?;
        if stored.schema != PATHS_SCHEMA
        {
            return Err(Error::Version("작업자 경로 설정의 버전을 지원하지 않습니다."));
        }
        stored.paths.validate()?;
        Ok(stored.paths)
    }

    /// @brief 동시에 바뀐 사용자 설정을 보호하면서 검토한 경로를 원자적으로 기록한다.
    pub fn save(&self, settings: &Path, expected: &Self) -> CoreResult<()>
    {
        self.validate()?;
        fs::create_dir_all(settings)?;
        let lock = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(settings.join(PATHS_LOCK))?;
        lock.lock()?;
        if &Self::read_saved(settings)? != expected
        {
            return Err(Error::Conflict("다른 창에서 작업자 경로가 바뀌었습니다. 창을 다시 열어 확인하십시오."));
        }
        write_atomic_state(settings, PATHS_FILE, &StoredPaths {schema:PATHS_SCHEMA,paths:self.clone()})
    }

    fn validate(&self) -> CoreResult<()>
    {
        if [&self.cad,&self.openems].into_iter().flatten().any(|path| !path.is_absolute())
        {
            return Err(Error::Schema("작업자에는 절대 경로를 선택하십시오."));
        }
        Ok(())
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

    /// @brief 선택한 검사 시각, 도구 응답과 경로를 새 JSON 파일에 보존한다.
    pub fn save_report(&self, target: &Path, paths: &DesktopRuntimePaths, scope: &str, gui_version: &str) -> CoreResult<()>
    {
        if !target.is_absolute() || target.file_name().is_none()
        {
            return Err(Error::Schema("진단 기록을 저장할 파일의 절대 경로를 선택하십시오."));
        }
        let worker = |path: &Option<PathBuf>, argument: &str, outcome: &Result<String,String>| {
            let (status, detail) = match outcome
            {
                Ok(response) => ("confirmed", response),
                Err(reason) => ("needs_attention", reason),
            };
            json!({"path":path,"probe":argument,"status":status,"detail":detail})
        };
        let report = json!({"schema":"rfad.desktop-runtime-diagnostics/0.1","checked_at":self.checked_at,
            "scope":scope,"platform":env::consts::OS,"architecture":env::consts::ARCH,
            "gpui_version":gui_version,"core_version":Self::core_version(),
            "cad":worker(&paths.cad,"--probe",&self.cad),"openems":worker(&paths.openems,"--help",&self.openems),
            "physics_validation":"not_assessed"});
        write_immutable(target, &serde_json::to_vec_pretty(&report)?)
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
    DESKTOP_PATHS.read().unwrap_or_else(PoisonError::into_inner).cad.clone().or_else(default_cad)
}

/// @brief 설치한 openEMS 실행 파일이나 명시 실행 경로를 찾는다.
pub fn native_openems() -> Option<PathBuf>
{
    DESKTOP_PATHS.read().unwrap_or_else(PoisonError::into_inner).openems.clone().or_else(default_openems)
}

fn default_cad() -> Option<PathBuf>
{
    engine_path("TRACEWAVE_CAD_WORKER","cad","tracewave-cad-worker")
}

fn default_openems() -> Option<PathBuf>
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
    use super::{DesktopRuntimePaths, Error, cad_version, openems_versions};

    /// @brief 오래된 창이나 상대 경로가 저장한 작업자 설정을 덮어쓰지 못한다.
    #[test]
    fn keeps_runtime_paths_after_stale_update()
    {
        let folder = tempfile::tempdir().unwrap();
        let empty = DesktopRuntimePaths::read_saved(folder.path()).unwrap();
        let selected = DesktopRuntimePaths {cad:Some(folder.path().join("worker.exe")),openems:None};
        selected.save(folder.path(), &empty).unwrap();
        assert!(matches!(empty.save(folder.path(), &empty), Err(Error::Conflict(_))));
        let relative = DesktopRuntimePaths {cad:None,openems:Some("openEMS".into())};
        assert!(matches!(relative.save(folder.path(), &selected), Err(Error::Schema(_))));
        assert!(DesktopRuntimePaths::read_saved(folder.path()).unwrap() == selected);
    }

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
