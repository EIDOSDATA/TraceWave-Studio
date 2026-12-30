//! @brief 실제 변경 개정별 동작과 당시 값, 최초 출처의 대조 상태를 네 열로 배치한다.

use super::*;

impl View
{
    /// @brief 개정은 앞부분만 보이더라도 전체 식별자는 접근성 이름과 선택 상세에 유지한다.
    pub(super) fn table(&self, frame: Frame, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let entries = rows(&self.records.page["rows"]);
        let headers = ["변경 후 개정", "동작", "변경 후 값", "최초 출처 사본"];
        let heading = div().id("geometry-history-columns").role(Role::Row).aria_row_index(0)
            .grid().grid_cols(4).bg(rgb(0xf4f7fb))
            .children(headers.into_iter().enumerate().map(|(i, title)|
            {
                div().id(format!("geometry-history-column-{i}")).role(Role::ColumnHeader)
                    .aria_column_index(i).aria_label(title).p_2().child(title)
            }));
        div().id("geometry-history-table").accessibility_id("geometry-history-table").role(Role::Table)
            .aria_label("개정별 도체 변경").aria_row_count(entries.len() + 1).aria_column_count(4)
            .flex().flex_col().min_w_0().border_1().border_color(rgb(EDGE))
            .child(heading)
            .children(entries.iter().enumerate().filter_map(|(index, change)|
            {
                let id = text(&change["revision_id"]);
                let short = id.get(..8).unwrap_or(id).to_owned();
                let selected = self.records.selection.index == index;
                let fields = [values::action(change).to_owned(), values::summary(change), values::origin(change).to_owned()];
                let caption = format!("{} · {id} · {} · {}", fields[0], fields[1], fields[2]);
                let target = Change::read(&self.records.page, index)?;
                let revision = if selected
                {
                    format!("선택 · {short}")
                }
                else
                {
                    short
                };
                let button = named_control(format!("geometry-history-row-{index}"), revision, 55 + index as isize)
                    .aria_label(caption.clone())
                    .rounded(gpui::px(0.)).border_color(rgb(EDGE))
                    .when(selected, |button|
                    {
                        button.aria_label(format!("{caption} · 선택됨"))
                            .text_color(rgb(ACCENT)).border_color(rgb(ACCENT)).bg(rgb(0xeaf3ff))
                    })
                    .focus(|style| style.border_color(rgb(0x20344c)))
                    .on_key_down(cx.listener(move |workspace, event, window, cx|
                    {
                        workspace.history_key(frame, event, window, cx);
                    }));
                let button = frame.bind(button, cx, move |workspace, window, cx|
                {
                    workspace.select_history(target, true, window, cx);
                });
                // Tab은 현재 상세의 행을 거치고 다른 개정은 방향키로 선택한다.
                let entry = &self.entries[index];
                let button = button.track_focus(&entry.handle().tab_stop(selected));
                let name = format!("geometry-history-line-{index}");
                Some(div().id(name.clone()).accessibility_id(name.clone()).role(Role::Row)
                    .aria_row_index(index + 1).aria_label(caption).aria_selected(selected)
                    .grid().grid_cols(4).border_t_1().border_color(rgb(EDGE))
                    .when(selected, |row| row.bg(rgb(0xeaf3ff)))
                    .child(div().id(format!("{name}-0")).role(Role::Cell).aria_column_index(0)
                        .aria_label(id.to_owned()).p_1().child(entry.track_input(button)))
                    .children(fields.into_iter().enumerate().map(|(i, value)|
                    {
                        let cell = format!("{name}-{}", i + 1);
                        div().id(cell.clone()).accessibility_id(cell).role(Role::Cell).aria_column_index(i + 1)
                            .aria_label(value.clone()).min_w_0().p_2().child(value)
                    })))
            }))
    }

    /// @brief 변경이 없는 페이지에서도 부모 이력의 순방향과 역방향 이동을 제공한다.
    pub(super) fn page_actions(&self, frame: Frame, cx: &mut Context<Workspace>) -> Div
    {
        div().flex().flex_wrap().gap_2()
            .when(self.records.destination(Request::Newer).is_some(), |bar|
            {
                let button = frame.bind(control("geometry-history-prev", "최근 개정 쪽", 67), cx,
                    |workspace, window, cx| workspace.page_geometry_history(Request::Newer, window, cx));
                bar.child(self.pages[0].track(button))
            })
            .when(self.records.destination(Request::Older).is_some(), |bar|
            {
                let button = frame.bind(control("geometry-history-next", "이전 개정 쪽", 68), cx,
                    |workspace, window, cx| workspace.page_geometry_history(Request::Older, window, cx));
                bar.child(self.pages[1].track(button))
            })
    }

    /// @brief 검증하지 못한 행 대신 원인과 다음 행동을 같은 위치에서 읽고 실행할 수 있게 한다.
    pub(super) fn unavailable(&self, message: &str, frame: Frame, cx: &mut Context<Workspace>) -> Div
    {
        let visible = message.split_once(' ').filter(|(code, _)| code.starts_with("E_"))
            .map_or(message, |(_, detail)| detail);
        let reason = format!("변경 이력을 확인할 수 없습니다. {visible}");
        let help = "프로젝트의 원래 개정 파일을 확인한 뒤 첫 구간부터 다시 조회하세요.";
        let alert = div().id("geometry-history-unavailable").accessibility_id("geometry-history-unavailable")
            .role(Role::Alert).aria_label(reason.clone()).text_color(rgb(0x852e14)).child(reason.clone());
        let heading = div().id("geometry-history-heading").accessibility_id("geometry-history-heading")
            .role(Role::Group).aria_label(format!("도체 변경 이력 · {reason} {help}"))
            .p_2().border_1().border_color(rgb(EDGE)).bg(rgb(0xfff3ed))
            .focus(|style| style.border_color(rgb(ACCENT)))
            .child(section_title("도체 변경 이력"))
            .child(crate::tool_icons::hint(alert, "변경 이력 진단", message, None))
            .child(help);
        let retry = frame.bind(control("geometry-history-retry", "변경 이력 다시 조회", 55), cx,
            |workspace, window, cx| workspace.page_geometry_history(Request::Retry, window, cx));
        div().flex().flex_col().gap_2()
            .child(self.heading.track_section(heading))
            .child(div().flex().child(self.retry.track(retry)))
    }
}
