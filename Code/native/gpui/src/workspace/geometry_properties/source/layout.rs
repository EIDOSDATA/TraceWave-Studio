//! @brief 원문·채택값·현재값 표와 조건·변경 이력을 같은 읽기 전용 작업대에 표시한다.

use super::*;
use crate::workspace::literature::card_title;

const EDGE: u32 = 0xd5deea;
const ACCENT: u32 = 0x1464ce;

impl SourceView
{
    /// @brief 명시적 열기와 원본 대조를 구분하고 출처가 없어도 저장된 편집값을 남긴다.
    pub(in crate::workspace::geometry_properties) fn render(&self, caption: &str, cx: &mut Context<Workspace>) -> Div
    {
        div().w_full().min_w_0().child(self.contents(caption, cx).id(self.frame.id()))
    }

    /// @brief 탭과 이력 구간 안의 자동화 요소는 현재 출처 화면의 수명에 귀속된다.
    fn contents(&self, caption: &str, cx: &mut Context<Workspace>) -> Div
    {
        let record = &self.report["adoption"];
        let evidence = &record["evidence"];
        let title = record["label"].as_str().map_or_else(|| caption.to_owned(), |label| format!("{caption} · {}", card_title(label)));
        let mut notice = self.notice.as_ref().map(|(message, failed)|
        {
            div().id("geometry-source-notice").accessibility_id("geometry-source-notice")
                .role(if *failed { Role::Alert } else { Role::Status }).aria_label(message.clone())
                .bg(rgb(if *failed { 0xffeeee } else { 0xeaf3ff })).p_2().child(message.clone())
        });
        let show_reader = self.page == Page::Values && self.reader.has_document();
        let frame = self.frame;
        let close = frame.bind(control("geometry-source-close", "속성으로 돌아가기", 48), cx,
            |workspace, window, cx| workspace.close_geometry_source(window, cx));
        let actions = div().flex().flex_wrap().items_center().gap_2()
            .child(section_title("출처와 채택 이력").flex_1().min_w(px(160.)))
            .child(self.focus.track(close))
            .when(self.picking.is_none(), |bar| bar.child(self.choose_button(evidence, cx)))
            .when(self.page != Page::History, |bar|
            {
                bar.child(self.frame.bind(control("geometry-source-copy", "출처 상세 복사", 50), cx,
                    |workspace, _, cx| workspace.copy_geometry_source(cx)))
            });
        let panel = div().w_full().min_w_0().flex().flex_col().gap_2().p_3().text_sm().text_color(rgb(0x20344c))
            .border_1().border_color(rgb(EDGE)).bg(rgb(0xffffff)).child(actions)
            .child(div().min_w_0().flex().flex_wrap().items_center().justify_between().gap_2().p_2().bg(rgb(0xf1f5fa))
                .child(label("geometry-source-title", title).min_w_0().text_color(rgb(0x20344c)))
                .child(label("geometry-source-object", format!("도체 ID {}", text(&self.report["geometry_id"])))))
            .child(div().min_w_0().flex().flex_wrap().gap_2().justify_between()
                .child(label("geometry-source-current", format!("현재 편집 개정 {}", text(&self.report["revision_id"]))))
                .when(!record.is_null(), |view| view.child(label("geometry-source-base",
                    format!("채택 전 개정 {}", text(&record["base_revision"]))))))
            .when_some(self.edits.as_ref(), |panel, edits| panel.child(edits.render()))
            .child(self.tabs(!record.is_null(), cx))
            .when(!show_reader, |view| view.children(notice.take()))
            .on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, window, cx|
            {
                if event.keystroke.key == "escape" && !event.is_held && !event.keystroke.modifiers.modified()
                    && frame.accepts(workspace)
                {
                    workspace.close_geometry_source(window, cx);
                    cx.stop_propagation();
                }
            }));
        if self.page == Page::History
        {
            return panel.child(self.history.render(record, self.frame, cx));
        }
        if record.is_null()
        {
            return panel.child(label("geometry-source-ref", format!("저장 출처 · {}", text(&self.report["source_ref"]))))
                .child(label("geometry-source-no-adoption", "이 도체에 연결된 템플릿 채택 기록이 없습니다.".to_owned()));
        }
        if self.page == Page::Assumptions
        {
            return panel.child(self.assumptions.render(record, self.frame, cx));
        }
        panel.when(show_reader, |panel| panel.child(self.reader.render(frame, evidence, notice, cx)))
            .child(dimensions(record)).child(documents::references(record))
            .child(label("geometry-source-policy",
                "현재 편집은 처음 채택한 출처 사본을 바꾸지 않습니다. 원문 파일 없이도 채택값과 미정 조건을 볼 수 있습니다.".to_owned())
                .bg(rgb(0xeaf3ff)).p_2())
    }

    /// @brief 직접 입력한 도체에 적용할 수 없는 채택 가정 탭은 생략한다.
    fn tabs(&self, adopted: bool, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let tabs = [
            ("geometry-source-values", "원문과 채택값", Page::Values),
            ("geometry-source-assumptions", "가정과 생략", Page::Assumptions),
            ("geometry-source-history", "변경 이력", Page::History),
        ];
        div().id("geometry-source-tabs").accessibility_id("geometry-source-tabs").role(Role::TabList)
            .aria_label("도체 출처 상세").flex().flex_wrap().gap_1().border_b_1().border_color(rgb(EDGE))
            .children(tabs.into_iter().enumerate().filter_map(|(index, (id, title, page))|
            {
                if !adopted && page == Page::Assumptions
                {
                    return None;
                }
                let selected = self.page == page;
                let tab = control(id, title, 51 + index as isize).role(Role::Tab).aria_selected(selected)
                    .rounded(px(0.)).bg(rgb(0xffffff)).border_color(rgb(0xffffff)).border_b_2()
                    .when(selected, |tab| tab.text_color(rgb(ACCENT)).border_color(rgb(ACCENT)))
                    .focus(|tab| tab.bg(rgb(0xeaf3ff)).border_color(rgb(ACCENT)));
                let tab = self.frame.bind(tab, cx,
                    move |workspace, window, cx| workspace.open_geometry_source_page(page, window, cx));
                if page == Page::Values
                {
                    return Some(self.values.track(tab));
                }
                Some(div().child(tab))
            }))
    }
}

/// @brief 기존 행의 접근성 이름과 ID를 유지하고 개별 열에도 원래 표시 단위를 전달한다.
fn dimensions(record: &Value) -> gpui::Stateful<Div>
{
    let values = rows(&record["values"]);
    div().id("geometry-source-table").accessibility_id("geometry-source-table").role(Role::Table)
        .aria_label("템플릿 매개변수 · 원문과 채택 당시 및 현재 편집 개정").aria_row_count(values.len() + 1).aria_column_count(5)
        .min_w_0().flex().flex_col().border_1().border_color(rgb(EDGE))
        .child(div().id("geometry-source-columns").role(Role::Row).aria_row_index(0)
            .grid().grid_cols(5).bg(rgb(0xf4f7fb)).children(["템플릿 항목", "원문", "채택 당시", "현재 매개변수", "상태"]
                .into_iter().enumerate().map(|(i, name)| div().id(format!("source-field-{i}"))
                    .role(Role::ColumnHeader).aria_column_index(i).aria_label(name).p_2().child(name))))
        .children(values.iter().enumerate().map(|(index, row)|
        {
            let amounts = [&row["original"], &row["adopted"], &row["current"]];
            let [original, adopted, current] = amounts.map(quantity);
            let data = [text(&row["label"]).to_owned(), original, adopted, current, text(&row["status"]).to_owned()];
            let name = format!("{} · 원문 {} · 채택 당시 {} · 현재 매개변수 {} · {}", data[0], data[1], data[2], data[3], data[4]);
            let key = format!("geometry-source-value-{index}");
            div().id(key.clone()).accessibility_id(key.clone()).role(Role::Row).aria_row_index(index + 1)
                .aria_label(name).grid().grid_cols(5).border_t_1().border_color(rgb(EDGE))
                .when(index % 2 == 1, |line| line.bg(rgb(0xf8fafd)))
                .children(data.into_iter().enumerate().map(|(column, value)|
                {
                    let id = format!("{key}-{column}");
                    div().id(id.clone()).accessibility_id(id).role(Role::Cell).aria_column_index(column)
                        .aria_label(value.clone()).min_w_0().p_2()
                        .when(column == 4 && value == "채택 이후 변경", |cell| cell.text_color(rgb(ACCENT)))
                        .child(match column
                        {
                            1..=3 => quantity::cell(amounts[column - 1]),
                            _ => div().min_w_0().child(value),
                        })
                }))
        }))
}
