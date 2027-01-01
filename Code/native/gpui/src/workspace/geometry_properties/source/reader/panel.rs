//! @brief 실제 바이트를 확인한 원문만 화면에서 읽거나 새 파일로 저장한다.

use super::*;

/// @brief 긴 원본 파일명은 제목 안에서 줄을 넘기되, 접근성 이름은 역할과 전체 파일명을 유지한다.
fn reader_title(title: String) -> gpui::Stateful<Div>
{
    section_title(title).accessibility_id("geometry-source-reader-title").text_sm().min_w_0().max_w_full()
}

impl Reader
{
    /// @brief 원문 종류와 현재 범위를 초점이 돌아오는 제목에 넣고 실패 시 열람과 저장을 막는다.
    pub(in crate::workspace::geometry_properties::source) fn render(
        &self, frame: Frame, navigation: &Navigation, evidence: &Value,
        notice: Option<gpui::Stateful<Div>>, cx: &mut Context<Workspace>,
    ) -> Div
    {
        let Some(file) = &self.current else
        {
            return div();
        };
        let heading = div().id("geometry-source-reader").accessibility_id("geometry-source-reader")
            .role(Role::Group).p_2().flex().flex_wrap().gap_2().items_center()
            .focus(|item| item.border_1().border_color(rgb(0x125ca5)));
        let panel = div().min_w_0().flex().flex_col().gap_1();
        if let Some(failure) = self.failure
        {
            let (message, action, hint) = failure.instructions();
            let title = format!("{message} · {}", file.title());
            let heading = heading.aria_label(title.clone()).bg(rgb(0xffeeee)).child(reader_title(title));
            let recover = frame.bind(control("geometry-source-recover", action, 58), cx,
                |workspace, window, cx| workspace.recheck_source(None, window, cx));
            return panel.child(self.focus.track_section(heading)).children(notice)
                .child(div().flex().flex_wrap().items_center().gap_2().child(self.recover.track(recover))
                    .child(hint));
        }
        let lines = file.lines();
        let title = file.title();
        let state = "봉인 원문 SHA-256 일치";
        let location = lines.map_or_else(|| title.clone(), |lines| format!("{title} · {}", lines.label()));
        let heading = heading.aria_label(format!("{location} · {state}")).bg(rgb(0xeaf3ff))
            .child(reader_title(title))
            .when_some(lines, |bar, lines| bar.child(label("geometry-source-lines", lines.label())))
            .child(div().flex_1())
            .child(state);
        let mut panel = panel.child(self.focus.track_section(heading)).children(notice);
        let review = &file.review;
        let name = text(&review["file_name"]);
        if file.role != "pdf"
        {
            panel = panel.child(member_actions(file, frame, navigation, evidence, &self.retry, cx))
                .child(label("geometry-source-chain", "원본 ZIP, 내부 ZIP, 선택한 파일의 SHA-256이 모두 일치합니다.".to_owned()));
        }
        panel = panel.child(label("geometry-source-file", format!("{name} · {}바이트", review["bytes"])))
            .child(label("geometry-source-verified-hash", format!("원문 SHA-256 {}", text(&review["sha256"]))));
        if let Some(source) = review["gerber"].as_str()
        {
            if let Some(lines) = lines
            {
                return panel.child(gerber::preview(source, lines, file.citations(evidence), frame, navigation, cx));
            }
            return panel.child(label("geometry-source-empty", "표시할 원문 줄이 없습니다.".to_owned()));
        }
        let pages = rows(&review["pdf_pages"]).iter().filter_map(Value::as_u64)
            .map(|page| page.to_string()).collect::<Vec<_>>();
        if !pages.is_empty()
        {
            panel = panel.child(label("geometry-source-pages", format!("카드에 기록된 참조 쪽 · {}", pages.join(", "))));
        }
        if file.role == "pdf" || file.saved.is_some()
        {
            return panel.child(navigation.pdf.track(frame.bind(control("geometry-source-system-pdf", "검증한 PDF 열기", 59), cx,
                |workspace, window, cx| workspace.open_checked_pdf(window, cx))));
        }
        panel.child(label("geometry-source-pdf-policy",
            "PDF는 검증 사본을 새 위치에 저장한 뒤 직접 열 수 있습니다.".to_owned()))
    }
}

/// @brief 현재 파일의 역할은 제목과 단추에서 함께 알리고 같은 단추는 원본 재대조에 사용한다.
fn member_actions(file: &Document, frame: Frame, navigation: &Navigation, evidence: &Value,
    retry: &FocusTarget, cx: &mut Context<Workspace>) -> Div
{
    div().flex().flex_wrap().gap_1()
        .children(documents::ROLES.into_iter().enumerate().filter_map(|(index, (role, id, title))|
        {
            if !rows(&evidence["members"]).iter().any(|entry| entry["role"] == role)
            {
                return None;
            }
            let button = control(id, title, 54 + index as isize).when(file.role == role, |item|
            {
                item.aria_label(format!("{title} · 선택됨 · 다시 대조")).bg(rgb(0xdceaf8)).border_color(rgb(0x1464ce))
            });
            Some(navigation.members[index].track(frame.bind(button, cx, move |workspace, window, cx|
            {
                workspace.recheck_source(Some(role), window, cx);
            })))
        }))
        .child(retry.track(frame.bind(control("geometry-source-save", "검증 사본 저장", 58), cx,
            |workspace, window, cx| workspace.save_source_file(window, cx))))
}
