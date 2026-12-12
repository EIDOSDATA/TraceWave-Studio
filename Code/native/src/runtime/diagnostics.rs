//! @brief 검사 당시에 선택한 작업자 경로와 응답을 독립된 JSON 기록으로 보존한다.

use super::{CoreResult, DesktopRuntimeCheck, DesktopRuntimePaths, Error};
use crate::project::write_immutable;
use serde::Serialize;
use std::env;
use std::path::Path;

#[cfg(test)]
mod tests;

/// @brief 적용 또는 후보 검사 한 건의 원래 필드 순서와 각 작업자의 상태를 유지한다.
#[derive(Serialize)]
struct Report<'a>
{
    schema: &'static str,
    checked_at: &'a str,
    scope: &'a str,
    platform: &'static str,
    architecture: &'static str,
    gpui_version: &'a str,
    core_version: &'static str,
    cad: Worker<'a>,
    openems: Worker<'a>,
    physics_validation: &'static str,
}

/// @brief 미구성 경로와 검사 실패 원인을 별개로 기록한다.
#[derive(Serialize)]
struct Worker<'a>
{
    path: Option<&'a str>,
    probe: &'static str,
    status: &'static str,
    detail: &'a str,
}

/// @brief JSON 문자열로 표현할 수 없는 파일명은 대체 문자로 변환하거나 경로 미구성으로 처리하지 않는다.
fn worker<'a>(path: Option<&'a Path>, probe: &'static str, outcome: &'a Result<String, String>) -> CoreResult<Worker<'a>>
{
    let path = path.map(|value|
    {
        value.to_str().ok_or(Error::Schema("작업자 경로를 진단 기록의 유니코드 문자열로 보존할 수 없습니다."))
    }).transpose()?;
    let (status, detail) = match outcome
    {
        Ok(response) => ("confirmed", response),
        Err(reason) => ("needs_attention", reason),
    };
    Ok(Worker { path, probe, status, detail })
}

impl DesktopRuntimeCheck
{
    /// @brief 선택한 검사 시각, 도구 응답과 경로를 새 JSON 파일에 보존한다.
    pub fn save_report(&self, target: &Path, paths: &DesktopRuntimePaths, scope: &str, gui_version: &str) -> CoreResult<()>
    {
        if !target.is_absolute() || target.file_name().is_none()
        {
            return Err(Error::Schema("진단 기록을 저장할 파일의 절대 경로를 선택하십시오."));
        }
        let report = Report
        {
            schema: "rfad.desktop-runtime-diagnostics/0.1",
            checked_at: &self.checked_at,
            scope,
            platform: env::consts::OS,
            architecture: env::consts::ARCH,
            gpui_version: gui_version,
            core_version: Self::core_version(),
            cad: worker(paths.cad.as_deref(), "--probe", &self.cad)?,
            openems: worker(paths.openems.as_deref(), "--help", &self.openems)?,
            physics_validation: "not_assessed",
        };
        write_immutable(target, &serde_json::to_vec_pretty(&report)?)
    }
}
