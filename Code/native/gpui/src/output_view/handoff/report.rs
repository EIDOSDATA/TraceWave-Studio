//! @brief 발행 전 검토 명세와 보고서 원문을 각각 줄 범위 및 파일 범위대로 표시한다.

mod preview;

use super::*;

impl OutputView
{
    /// @brief 실제 목록과 별도로 매니페스트를 포함한 전체 항목 수와 제외 근거를 알린다.
    pub(super) fn render_package_review(&self, review: &Review, cx: &mut Context<Workspace>) -> Div
    {
        let form = &self.handoff;
        let candidate = &review.candidate;
        let files = rows(&candidate["files"]);
        let start = form.file_page;
        let count = candidate["file_count"].as_u64().map(|value| value as usize).unwrap_or(files.len() + 1);
        let title = format!("검토한 파일 {}~{}번 · 매니페스트 포함 ZIP 총 {count}개", (start + 1).min(files.len()),
            (start + PAGE).min(files.len()));
        let heading = group("handoff-files", title.clone()).child(section_title(title).text_sm());
        let mut table = div().min_w_0().flex().flex_col().gap_1().child(form.focus.files.track_section(heading))
            .child(label("handoff-estimate", format!("예상 ZIP {}바이트", candidate["estimated_bytes"])))
            .child(label("handoff-review-revision", format!("개정 {}", text_value(&candidate["revision_id"]))))
            .child(label("handoff-review-hash", format!("검토 SHA-256 {}", text_value(&candidate["review_hash"]))))
            .when_some(candidate["included_count"].as_u64(), |list, count| list.child(label("handoff-review-included",
                format!("포함 원문 {count}개 · 근거 {}건", candidate["evidence_count"])))
                .child(label("handoff-review-copies", scope::coverage(rows(&candidate["preview_records"]), offset(candidate, "evidence_count")))))
            .when_some(candidate["missing_count"].as_u64(), |list, count| list.child(label("handoff-archive-omissions",
                format!("제외·누락 {count}건 · 전체 파일 {}개", candidate["file_count"]))))
            .when(offset(candidate, "file_count") > files.len() + 1, |list|
                list.child(label("handoff-files-partial",
                    format!("복원용 전체 항목 중 먼저 반환된 {}개만 표시합니다.", files.len()))))
            .when(form.kind == Kind::Archive, |list| list
                .child(label("handoff-limit-0", scope::sharing(form)))
                .child(label("handoff-limit-1", "세션, 작업, 전송, 요청 영수증과 실행 환경은 제외합니다. 복원만으로 계산하지 않습니다.".to_owned())))
            .when(form.kind == Kind::Handoff, |list| list
                .children(rows(&candidate["limitations"]).iter().filter_map(Value::as_str).enumerate()
                    .map(|(index, line)| label(format!("handoff-limit-{index}"), line.to_owned()))));
        for (index, file) in files.iter().skip(start).take(PAGE).enumerate()
        {
            let name = text_value(&file["uri"]);
            let text = format!("{name} · {}바이트 · SHA-256 {}", file["bytes"], text_value(&file["sha256"]));
            table = table.child(label(format!("handoff-file-{index}"), text).min_w_0().border_b_1().border_color(rgb(0xd5deea)));
        }
        if form.kind == Kind::Archive
        {
            table = table.child(scope::omissions(rows(&candidate["omitted_preview"]), offset(candidate, "missing_count")));
        }
        let buttons = div().flex().flex_wrap().gap_1()
            .when(start > 0, |row| row.child(page_button(control("handoff-files-back", "이전 파일", 187),
                Page::Files(start.saturating_sub(PAGE)), cx)))
            .when(start + PAGE < files.len(), |row| row.child(page_button(control("handoff-files-more", "다음 파일", 188),
                Page::Files(start + PAGE), cx)))
            .when(candidate["report_markdown"].is_string(), |row|
            {
                let button = control("handoff-report-toggle", "보고서 미리보기", 189).aria_expanded(form.show_report);
                row.child(command(button, cx, |view, _, _|
                {
                    view.require_draft(Kind::Handoff)?;
                    let form = &mut view.handoff;
                    form.show_report = !form.show_report;
                    Ok(form.show_report.then(|| form.focus.report.handle()))
                }))
            });
        table.child(buttons)
            .when(form.show_report, |panel| panel.child(render_report(candidate, form, cx)))
    }
}

/// @brief 보고서의 공백 줄을 포함해 원래 줄 번호로 접근성 식별자를 부여한다.
fn render_report(candidate: &Value, form: &HandoffView, cx: &mut Context<Workspace>) -> Div
{
    let start = form.report_page;
    let markdown = candidate["report_markdown"].as_str().unwrap_or_default();
    let total = markdown.lines().count();
    let end = (start + REPORT_PAGE).min(total);
    let range = format!("보고서 {}~{}줄 · 총 {}줄", (start + 1).min(total), end, total);
    let mode = if form.report_source
    {
        "읽기 보기"
    }
    else
    {
        "원문 보기"
    };
    let heading = group("handoff-report", range.clone()).text_sm()
        .child(label("handoff-report-lines", range))
        .child(div().flex().flex_wrap().gap_1()
            .when(start > 0, |row| row.child(page_button(control("handoff-report-back", "이전 보고서 줄", 191),
                Page::Report(start.saturating_sub(REPORT_PAGE)), cx)))
            .when(end < total, |row| row.child(page_button(control("handoff-report-more", "다음 보고서 줄", 192),
                Page::Report(end), cx)))
            .child(command(control("handoff-report-mode", mode, 193), cx, |view, _, _|
            {
                view.require_draft(Kind::Handoff)?;
                let form = &mut view.handoff;
                form.report_source = !form.report_source;
                Ok(Some(form.focus.report.handle()))
            })));
    let body = if form.report_source
    {
        div().min_w_0().flex().flex_col().gap_1()
            .children(markdown.lines().skip(start).take(REPORT_PAGE).enumerate().filter(|(_, line)| !line.trim().is_empty())
                .map(|(index, line)| label(format!("handoff-report-line-{}", start + index + 1), line.to_owned())))
    }
    else
    {
        preview::render(markdown, start, end)
    };
    div().min_w_0().flex().flex_col().gap_1().text_sm()
        .child(form.focus.report.track_section(heading))
        .child(body)
}

/// @brief 파일과 보고서의 페이지 위치를 섞지 않는다.
enum Page
{
    Files(usize),
    Report(usize),
}

/// @brief 페이지를 바꿀 때 사라질 수 있는 버튼 대신 현재 읽을 그룹에 초점을 돌린다.
fn page_button(button: Stateful<Div>, page: Page, cx: &mut Context<Workspace>) -> Stateful<Div>
{
    command(button, cx, move |view, _, _|
    {
        view.require_draft(view.handoff.kind)?;
        let form = &mut view.handoff;
        let review = form.review.as_ref().ok_or(Error::Conflict("인계 범위를 다시 검토하십시오."))?;
        let candidate = &review.candidate;
        let focus = match page
        {
            Page::Files(start) if start < rows(&candidate["files"]).len() =>
            {
                form.file_page = start;
                form.focus.files.handle()
            }
            Page::Report(start) if form.show_report && start < candidate["report_markdown"].as_str()
                .map(|text| text.lines().count()).unwrap_or(0) =>
            {
                form.report_page = start;
                form.focus.report.handle()
            }
            _ => return Err(Error::Conflict("현재 검토한 범위에 해당 페이지가 없습니다.")),
        };
        Ok(Some(focus))
    })
}
