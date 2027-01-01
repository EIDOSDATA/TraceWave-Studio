//! @brief 발행 전 검토 명세와 보고서 원문을 각각 줄 범위 및 파일 범위대로 표시한다.

mod actions;
mod navigation;
mod preview;

use super::*;
use actions::{Action, Location};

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
        let location = Location::new(form, review);
        let buttons = div().flex().flex_wrap().gap_1()
            .when(start > 0, |row| row.child(location.bind(control("handoff-files-back", "이전 파일", 187),
                Action::Files(start.saturating_sub(PAGE)), cx)))
            .when(start + PAGE < files.len(), |row| row.child(location.bind(control("handoff-files-more", "다음 파일", 188),
                Action::Files(start + PAGE), cx)))
            .when(candidate["report_markdown"].is_string(), |row|
            {
                let button = control("handoff-report-toggle", "보고서 미리보기", 189).aria_expanded(form.show_report);
                row.child(form.buttons.toggle.track(location.bind(button, Action::Toggle, cx)))
            });
        table.child(buttons)
            .when(form.show_report, |panel| panel.child(render_report(review, form, &location, cx)))
    }
}

/// @brief 긴 근거 표에서 제목이 사라져도 속성 패널에 현재 줄과 복귀 방법을 남긴다.
pub(super) fn position(form: &HandoffView) -> Option<Div>
{
    let number = form.report_line?;
    if !form.show_report || number <= form.report_page || number > form.report_page + REPORT_PAGE
    {
        return None;
    }
    let (mode, action) = if form.report_source
    {
        ("보고서 원문", "원문 줄에서 Esc로 표 복귀")
    }
    else
    {
        ("근거 표", "이름에서 Enter로 원문 보기")
    };
    Some(div().min_w_0().flex().flex_col().gap_1().bg(rgb(0xf0f5fc)).p_2()
        .border_l_2().border_color(rgb(0x1464ce))
        .child(label("handoff-report-position", format!("{mode} · {number}번째 줄")))
        .child(label("handoff-report-action", action.to_owned())))
}

/// @brief 보고서의 공백 줄을 포함해 원래 줄 번호로 접근성 식별자를 부여한다.
fn render_report(review: &Review, form: &HandoffView, location: &Location, cx: &mut Context<Workspace>) -> Div
{
    let start = form.report_page;
    let markdown = review.candidate["report_markdown"].as_str().unwrap_or_default();
    let total = markdown.lines().count();
    let end = (start + REPORT_PAGE).min(total);
    let range = format!("보고서 {}~{}줄 · 총 {}줄", (start + 1).min(total), end, total);
    let links = navigation::Links::new(form, location, markdown);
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
        .child(div().flex().flex_wrap().items_center().gap_1()
            .when(start > 0, |row| row.child(location.bind(control("handoff-report-back", "이전 보고서 줄", 191),
                Action::Report(start.saturating_sub(REPORT_PAGE)), cx)))
            .when(end < total, |row| row.child(location.bind(control("handoff-report-more", "다음 보고서 줄", 192),
                Action::Report(end), cx)))
            .child(form.buttons.mode.track(location.bind(control("handoff-report-mode", mode, 193), Action::Mode, cx)))
            .when_some(links.hint(), |row, hint| row.child(label("handoff-report-keys", hint))));
    let body = if form.report_source
    {
        div().min_w_0().flex().flex_col().gap_1()
            .children(markdown.lines().skip(start).take(REPORT_PAGE).enumerate().filter(|(_, line)| !line.trim().is_empty())
                .map(|(index, line)|
                {
                    let number = start + index + 1;
                    let text = label(format!("handoff-report-line-{number}"), line.to_owned());
                    links.source(number, line, text, form, cx)
                }))
    }
    else
    {
        preview::render(markdown, start, end, &links, form, cx)
    };
    div().min_w_0().flex().flex_col().gap_1().text_sm()
        .child(form.focus.report.track_section(heading))
        .child(body)
}
