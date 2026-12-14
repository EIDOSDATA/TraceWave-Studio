//! @brief 원본을 읽을 때 봉인 근거를 확인하고 표시용 줄바꿈과 원문 바이트를 분리한다.

mod event;
mod layout;

pub(super) use event::event_buttons;
#[cfg(test)]
mod tests;

use std::ops::Range;
use gpui::{Context, Div, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

use super::{JobView, Workspace, reference, command, control, events::{EventView, action}, identity, label, named_control, section_title, text};

const PAGE_BYTES: usize = 1024;

/// @brief 실행 작업의 원래 입력과 검증을 통과한 파일의 출처만 함께 보관한다.
pub(super) struct LogView
{
    pub(super) owner: Uuid,
    job: Uuid,
    run: String,
    input: String,
    path: String,
    reference: Value,
    original_utf8: bool,
    content: String,
    pages: Vec<Range<usize>>,
    page: usize,
    checked: Option<Result<()>>,
}

impl LogView
{
    /// @brief 사용자 로그를 변경하지 않고 화면용 문자열에만 UTF-8 대체와 줄바꿈을 적용한다.
    fn open(project: &Project, job: Uuid, run: String, input: String, path: String) -> Result<Self>
    {
        let (raw, reference) = read(project, job, &run, &input, &path)?;
        let decoded = String::from_utf8_lossy(&raw);
        let original_utf8 = matches!(&decoded, std::borrow::Cow::Borrowed(_));
        let content = decoded.replace("\r\n", "\n").replace('\r', "\n");
        let pages = page_ranges(&content);
        Ok(Self
        {
            owner: Uuid::new_v4(),
            job,
            run,
            input,
            path,
            reference,
            original_utf8,
            content,
            pages,
            page: 0,
            checked: None,
        })
    }

    /// @brief 같은 파일명으로 대체된 다른 자료를 받아들이지 않고 봉인 원문과 다시 비교한다.
    fn recheck(&self, project: &Project) -> Result<()>
    {
        let (_, current) = read(project, self.job, &self.run, &self.input, &self.path)?;
        if current != self.reference
        {
            return Err(Error::Integrity("현재 로그의 원본 참조가 열 때 확인한 기록과 다릅니다."));
        }
        Ok(())
    }
}

/// @brief 앞서 선택한 완료 작업의 실행과 입력 개정이 여전히 같을 때만 코어에서 원문을 읽는다.
fn read(project: &Project, job: Uuid, run: &str, input: &str, path: &str) -> Result<(Vec<u8>, Value)>
{
    let same = project.desktop_job_list().iter().any(|row|
    {
        identity(&row["id"]) == Some(job) && row["run_id"] == run && row["state"] == "completed"
            && text(&row["revision"]) == input
    });
    if !same
    {
        return Err(Error::Conflict("선택한 작업과 현재 기록의 실행 또는 입력 개정이 다릅니다."));
    }
    let (raw, reference) = project.desktop_job_log(job, path)?;
    if !matches_source(&reference, run, path, raw.len())
    {
        return Err(Error::Integrity("해석 로그의 경로 또는 원본 크기가 선택한 실행과 다릅니다."));
    }
    Ok((raw, reference))
}

/// @brief 바이트 해시 검증은 코어에서 맡고 화면의 실행·상대 파일과 새 참조를 추가 대조한다.
fn matches_source(reference: &Value, run: &str, path: &str, bytes: usize) -> bool
{
    reference["bytes"].as_u64() == Some(bytes as u64)
        && reference["uri"].as_str().is_some_and(|uri| uri.ends_with(&format!("/runs/{run}/{path}")))
        && reference["sha256"].as_str().is_some_and(|sha| sha.len() == 64
            && sha.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

/// @brief 완료 작업에서 사용자가 고른 원문만 열고 키보드와 접근성 명령에 같은 출처 검사를 적용한다.
pub(super) fn buttons(generation: Uuid, job: Uuid, row: &Value, detail: &Value, cx: &mut Context<Workspace>) -> Div
{
    div().flex().flex_wrap().gap_2().children(detail["sealed_logs"].as_array().into_iter().flatten()
        .enumerate().filter_map(|(index, log)|
        {
            let path = log.as_str()?.to_owned();
            let run = text(&row["run_id"]).to_owned();
            let input = text(&row["revision"]).to_owned();
            let id = format!("job-open-log-{index}");
            let button = named_control(format!("{id}-{generation}-{run}"), caption(&path, index), 49 + index as isize)
                .accessibility_id(id);
            Some(command(button, Some(job), cx, move |workspace, window, cx|
            {
                if workspace.jobs.as_ref().is_some_and(|view| view.cancel_generation == generation)
                {
                    open(workspace, job, &run, &input, &path, window, cx);
                }
            }))
        }))
}

/// @brief 작업표와 이벤트 검색에서 동일한 파일 검증과 초점 이동을 사용한다.
fn open(workspace: &mut Workspace, job: Uuid, run: &str, input: &str, path: &str,
    window: &mut Window, cx: &mut Context<Workspace>)
{
    let Some(view) = workspace.jobs.as_mut() else
    {
        return;
    };
    if verify(view, &workspace.project, job).is_err()
    {
        workspace.error = None;
        cx.notify();
        return;
    }
    match LogView::open(&workspace.project, job, run.to_owned(), input.to_owned(), path.to_owned())
    {
        Ok(log) =>
        {
            view.log = Some(log);
            workspace.error = None;
            view.log_focus.focus(window, cx);
            workspace.scroll.set_offset(Default::default());
        }
        Err(error) => workspace.error = Some(error.to_string()),
    }
    cx.notify();
}

/// @brief 작업표와 이벤트 어느 경로에서나 원문을 열거나 대조할 때 현재 출처를 확인한다.
fn verify(view: &mut JobView, project: &Project, job: Uuid) -> Result<()>
{
    if let Some(events) = view.events.as_mut()
    {
        events.refresh_source(project);
        return events.verify_source();
    }
    view.reference = reference::read(project, job);
    let rows = project.desktop_job_list();
    let row = rows.iter().find(|row| identity(&row["id"]) == Some(job))
        .ok_or(Error::Conflict("선택한 작업이 없습니다."))?;
    reference::check(&view.reference, row)
        .map_err(|_| Error::Integrity("작업 출처를 확인할 수 없습니다. 원본을 복원하고 다시 조회하세요."))
}

/// @brief 단추는 급전과 계산 종류를 표시하고 봉인한 원문 경로는 로그의 속성에 보존한다.
fn caption(path: &str, index: usize) -> String
{
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let kind = match name
    {
        "native.log" => "해석",
        "nf2ff.log" => "원거리장",
        _ => return format!("로그 {} 열기", index + 1),
    };
    if let Some(number) = folder.rsplit('/').next().and_then(|part| part.strip_prefix("excitation-"))
        .and_then(|value| value.parse::<u64>().ok())
    {
        return format!("급전 {number} · {kind} 로그 열기");
    }
    format!("{kind} 로그 열기")
}

/// @brief 코드 포인트를 분할하지 않고, 가능하면 줄 끝에서 페이지를 나눈다.
fn page_ranges(content: &str) -> Vec<Range<usize>>
{
    let mut pages = Vec::new();
    let mut start = 0;
    while start + PAGE_BYTES < content.len()
    {
        let limit = content.floor_char_boundary(start + PAGE_BYTES);
        let trailing_half = content.ceil_char_boundary(start + PAGE_BYTES / 2);
        let end = content[trailing_half..limit].rfind('\n').map_or(limit, |line| trailing_half + line + 1);
        pages.push(start..end);
        start = end;
    }
    pages.push(start..content.len());
    pages
}
