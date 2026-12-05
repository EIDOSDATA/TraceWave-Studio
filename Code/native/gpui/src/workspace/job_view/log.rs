//! @brief 선택한 완료 해석의 봉인 로그를 확인하고 읽을 수 있는 크기로 표시한다.

use std::ops::Range;

use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::Project;
use uuid::Uuid;

use super::{Workspace, control, label, named_control, section_title, text};

const PAGE_BYTES: usize = 1024;

pub(super) struct LogView
{
    job: Uuid,
    run: String,
    input: String,
    path: String,
    reference: Value,
    original_utf8: bool,
    content: String,
    pages: Vec<Range<usize>>,
    page: usize,
}

impl LogView
{
    /// @brief 원본을 보존하며 화면에 쓸 텍스트와 페이지 범위를 만든다.
    fn new(job: Uuid, run: String, input: String, path: String, raw: &[u8], reference: Value) -> Self
    {
        let decoded = String::from_utf8_lossy(raw);
        let original_utf8 = matches!(&decoded, std::borrow::Cow::Borrowed(_));
        let content = decoded.replace("\r\n", "\n").replace('\r', "\n");
        let pages = page_ranges(&content);
        Self { job, run, input, path, reference, original_utf8, content, pages, page: 0 }
    }

    /// @brief 작업 입력 개정과 현재 편집 개정, 봉인 정보 및 선택한 페이지를 제공한다.
    pub(super) fn render(&self, project: &Project, focus: &FocusHandle, cx: &mut Context<Workspace>) -> Div
    {
        let content = self.pages.get(self.page).map_or("", |range| &self.content[range.clone()]);
        let page_status = format!("{} / {} 페이지", self.page + 1, self.pages.len());
        div().w_full().flex().flex_col().gap_2()
            .child(section_title("로그와 진단"))
            .child(control("job-log-back", "선택 작업으로 돌아가기", 24).self_start().track_focus(focus)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.open_jobs(window, cx))))
            .child(label("job-log-job", format!("작업 {}", self.job)))
            .child(label("job-log-run", format!("해석 실행 {}", self.run)))
            .child(label("job-log-input-revision", format!("실행 입력 개정 {}", self.input)))
            .child(label("job-log-current-revision", format!("현재 편집 개정 {}", project.head())))
            .child(label("job-log-path", format!("원문 {}", self.path)))
            .child(label("job-log-proof", format!("봉인 확인 · {}바이트 · SHA-256 {}",
                self.reference["bytes"], text(&self.reference["sha256"]))))
            .when(!self.original_utf8, |panel| panel.child(label("job-log-encoding",
                "원문에 UTF-8로 표시할 수 없는 바이트가 있어 대체 문자를 사용했습니다.".to_owned())))
            .child(div().flex().gap_2()
                .when(self.page > 0, |panel| panel.child(page_button(
                    "job-log-previous", "이전 로그 페이지", 25, self.page - 1, cx)))
                .when(self.page + 1 < self.pages.len(), |panel| panel.child(page_button(
                    "job-log-next", "다음 로그 페이지", 26, self.page + 1, cx))))
            .child(div().id("job-log-page").accessibility_id("job-log-page").role(Role::Status)
                .aria_label(page_status.clone()).child(page_status))
            .child(label("job-log-content", content.to_owned()).font_family("Consolas").p_3()
                .border_1().border_color(rgb(0xd0d8e3)).bg(rgb(0xf8fafc)))
    }
}

/// @brief 완료 작업에 봉인된 원문에만 열기 버튼을 제공한다.
pub(super) fn buttons(job: Uuid, row: &Value, detail: &Value, cx: &mut Context<Workspace>) -> Div
{
    div().flex().flex_wrap().gap_2().children(detail["sealed_logs"].as_array().into_iter().flatten().enumerate()
        .filter_map(|(index, log)| {
            let path = log.as_str()?.to_owned();
            let run = text(&row["run_id"]).to_owned();
            let input = text(&row["revision"]).to_owned();
            Some(named_control(format!("job-open-log-{index}"), format!("{path} 열기"), 47 + index as isize)
                .on_click(cx.listener(move |workspace, _, window, cx| {
                    workspace.open_job_log(job, &run, &input, &path, window, cx);
                })))
        }))
}

impl Workspace
{
    /// @brief 선택 작업의 봉인 로그가 검증되면 본문을 열고 되돌아가기 버튼에 초점을 둔다.
    fn open_job_log(&mut self, job: Uuid, run: &str, input: &str, path: &str,
        window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = self.jobs.as_mut() else
        {
            return;
        };
        match self.project.desktop_job_log(job, path)
        {
            Ok((raw, reference)) =>
            {
                view.log = Some(LogView::new(job, run.to_owned(), input.to_owned(), path.to_owned(), &raw, reference));
                self.error = None;
                view.log_focus.focus(window, cx);
                self.scroll.set_offset(Default::default());
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }
}

/// @brief 페이지를 전환한 뒤 상단의 되돌아가기 버튼부터 다시 탐색할 수 있게 한다.
fn page_button(id: &'static str, title: &'static str, tab: isize, page: usize, cx: &mut Context<Workspace>)
    -> gpui::Stateful<Div>
{
    control(id, title, tab).on_click(cx.listener(move |workspace, _, window, cx| {
        if let Some(view) = workspace.jobs.as_mut()
        {
            if let Some(log) = view.log.as_mut()
            {
                log.page = page;
                view.log_focus.focus(window, cx);
                workspace.scroll.set_offset(Default::default());
                cx.notify();
            }
        }
    }))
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

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn pages_preserve_multibyte_lines()
    {
        let content = format!("{}\n겨울\n{}", "한".repeat(250), "글".repeat(1000));
        let pages = page_ranges(&content);
        assert_eq!(&content[pages[0].clone()], format!("{}\n겨울\n", "한".repeat(250)));
        assert!(pages.iter().all(|range| range.len() <= PAGE_BYTES));
        assert_eq!(pages.iter().map(|range| &content[range.clone()]).collect::<String>(), content);
        assert_eq!(page_ranges(""), vec![0..0]);
    }
}
