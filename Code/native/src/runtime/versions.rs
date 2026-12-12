//! @brief 환경 검사와 해석 로그의 실제 작업자 버전을 같은 기준으로 판독한다.

use crate::solver::{CSXCAD_VERSION, OPENEMS_VERSION};
use serde::Deserialize;

#[cfg(test)]
mod tests;

/// @brief CAD 작업자의 CMake 구성에서 지정한 OpenCASCADE 버전이다.
const OCCT_VERSION: &str = "7.9.3";

/// @brief 같은 필드가 두 번 나타나는 응답은 마지막 값으로 덮어쓰지 않는다.
#[derive(Deserialize)]
struct CadProbe
{
    probe: String,
    occt: String,
}

/// @brief 임시 형상 검사를 마치고 정상 종료한 CAD 작업자의 프로토콜과 실제 버전을 확인한다.
pub(super) fn cad_version(response: Vec<u8>) -> Result<String, String>
{
    let data: CadProbe = serde_json::from_slice(&response)
        .map_err(|_| "OCCT 연결 응답을 해석할 수 없습니다.".to_owned())?;
    if data.probe != "tracewave.cad.probe/1" || data.occt.trim().is_empty() || data.occt.chars().any(char::is_control)
    {
        return Err("OCCT 연결 응답에서 검사 ID 또는 버전을 찾을 수 없습니다.".to_owned());
    }
    if data.occt != OCCT_VERSION
    {
        return Err(format!("OCCT {} · 지원 버전 OCCT {OCCT_VERSION} 작업자를 구성하십시오.", data.occt));
    }
    Ok(format!("OCCT {} · 임시 형상 유효", data.occt))
}

/// @brief 같은 버전이 반복되면 하나로 읽고 서로 다른 버전이 섞인 응답은 확정하지 않는다.
fn one_version<'a>(mut rows: impl Iterator<Item = &'a str>, component: &str) -> Result<&'a str, String>
{
    let version = rows.next().map(str::trim).filter(|value| !value.is_empty())
        .ok_or_else(|| format!("openEMS 응답에서 {component} 버전을 찾을 수 없습니다."))?;
    if rows.any(|next| next.trim() != version)
    {
        return Err(format!("openEMS 응답에 서로 다른 {component} 버전이 기록됐습니다."));
    }
    Ok(version)
}

/// @brief 도구 이름과 전체 버전이 일치해야 현재 실행의 지원 조합으로 인정한다.
pub(crate) fn openems_identity(log: &str) -> Result<String, String>
{
    let engine = log.lines().filter_map(|line| line.trim().strip_prefix("| openEMS "))
        .filter_map(|line| line.split_once(" -- version v").map(|(_, version)| version));
    let library = log.lines().filter_map(|line| line.trim().strip_prefix("CSXCAD -- Version: v"));
    let engine = one_version(engine, "openEMS")?;
    let csx = one_version(library, "CSXCAD")?;
    let versions = format!("openEMS {engine} · CSXCAD {csx}");
    if engine != OPENEMS_VERSION || csx != CSXCAD_VERSION
    {
        return Err(format!("{versions} · 지원 조합 openEMS {OPENEMS_VERSION} / CSXCAD {CSXCAD_VERSION}을 구성하십시오."));
    }
    Ok(versions)
}

/// @brief 도움말 표준 출력과 오류 출력에서 실제 엔진과 연결한 CSXCAD를 확인한다.
pub(super) fn openems_versions(response: Vec<u8>) -> Result<String, String>
{
    openems_identity(&String::from_utf8_lossy(&response))
}
