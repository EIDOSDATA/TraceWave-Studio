//! @brief 실제 바이트를 확인한 원문만 화면에서 읽거나 새 파일로 저장한다.

use super::*;

impl Reader
{
    /// @brief 대조 실패와 성공을 동시에 표시하지 않으며 종료 시 모든 원문 경로와 내용을 버린다.
    pub(in crate::workspace::geometry_properties::source) fn render(
        &self, evidence: &Value, notice: Option<gpui::Stateful<Div>>, cx: &mut Context<Workspace>,
    ) -> Div
    {
        let Some(file) = &self.current else
        {
            return div();
        };
        let state = if self.failed { "원문 대조 실패" } else { "봉인 원문 SHA-256 일치" };
        let heading = div().id("geometry-source-reader").accessibility_id("geometry-source-reader")
            .role(Role::Group).aria_label(state).p_2().bg(rgb(if self.failed { 0xffeeee } else { 0xeaf3ff }))
            .child(section_title(state).text_sm());
        let mut panel = div().min_w_0().flex().flex_col().gap_1()
            .child(self.focus.track_section(heading)).children(notice);
        if self.failed
        {
            return panel.child(control("geometry-source-recover", "이전 원본 다시 대조", 58)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.recheck_source(None, window, cx))));
        }
        let review = &file.review;
        let name = text(&review["file_name"]);
        if file.role != "pdf"
        {
            let actions = div().flex().flex_wrap().gap_1()
                .children(documents::ROLES.into_iter().enumerate().filter_map(|(index, (role, id, title))|
                {
                    if !rows(&evidence["members"]).iter().any(|entry| entry["role"] == role)
                    {
                        return None;
                    }
                    Some(control(id, title, 54 + index as isize)
                        .when(file.role == role, |item| item.bg(rgb(0xdceaf8)).border_color(rgb(0x1464ce)))
                        .on_click(cx.listener(move |workspace, _, window, cx|
                        {
                            workspace.recheck_source(Some(role), window, cx);
                        })))
                }))
                .child(control("geometry-source-save", "검증 사본 저장", 58)
                    .on_click(cx.listener(|workspace, _, window, cx| workspace.save_source_file(window, cx))));
            panel = panel.child(actions).child(label("geometry-source-chain",
                "원본 ZIP, 내부 ZIP, 선택한 파일의 SHA-256이 모두 일치합니다.".to_owned()));
        }
        panel = panel.child(label("geometry-source-file", format!("{name} · {}바이트", review["bytes"])))
            .child(label("geometry-source-verified-hash", format!("원문 SHA-256 {}", text(&review["sha256"]))));
        if let Some(source) = review["gerber"].as_str()
        {
            return panel.child(gerber::preview(source, file, evidence, cx));
        }
        let pages = rows(&review["pdf_pages"]).iter().filter_map(Value::as_u64)
            .map(|page| page.to_string()).collect::<Vec<_>>();
        if !pages.is_empty()
        {
            panel = panel.child(label("geometry-source-pages", format!("카드에 기록된 참조 쪽 · {}", pages.join(", "))));
        }
        if file.role == "pdf" || file.saved.is_some()
        {
            return panel.child(control("geometry-source-system-pdf", "검증한 PDF 열기", 59)
                .on_click(cx.listener(|workspace, _, _, cx| workspace.open_checked_pdf(cx))));
        }
        panel.child(label("geometry-source-pdf-policy",
            "PDF는 검증 사본을 새 위치에 저장한 뒤 직접 열 수 있습니다.".to_owned()))
    }
}
