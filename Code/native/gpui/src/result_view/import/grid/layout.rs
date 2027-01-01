//! @brief 실제 셀 경계로 가려진 부분만 이동하고 현재 값은 표 위에도 표시한다.

use super::{Area, Draft, Move, Position, Reader, Workspace};
use crate::result_view::{status, table::table_with_cells};
use gpui::{Context, Div, Pixels, Stateful, div, prelude::*, px, rgb};

/// @brief 큰 칸은 시작을 맞추고 나머지는 가까운 가장자리까지만 움직인다.
fn shift(start: Pixels, end: Pixels, first: Pixels, last: Pixels) -> Pixels
{
    if first < start || last - first > end - start
    {
        start - first
    }
    else
    {
        (end - last).min(px(0.))
    }
}

/// @brief 표본 안내와 번호·이동 단추가 함께 보이도록 표 안에서만 행을 스크롤한다.
fn grid_height(viewport: Option<Pixels>) -> Pixels
{
    viewport.map_or(px(250.), |height| (height - px(198.)).clamp(px(105.), px(250.)))
}

impl Reader
{
    /// @brief 새 선택과 창 크기 변경에만 반응해 이후의 수동 스크롤을 되돌리지 않는다.
    fn reveal(&self, row: Div) -> Div
    {
        let column = self.position.column;
        let scroll = self.scroll.clone();
        let shown = self.shown.clone();
        row.on_children_prepainted(move |cells, window, _|
        {
            let Some(cell) = cells.get(column) else
            {
                return;
            };
            let bounds = scroll.bounds();
            if shown.replace(Some(bounds.size)) == Some(bounds.size)
            {
                return;
            }
            let mut offset = scroll.offset();
            offset.x += shift(bounds.left() + px(4.), bounds.right() - px(4.), cell.left(), cell.right());
            offset.y += shift(bounds.top() + px(2.), bounds.bottom() - px(2.), cell.top(), cell.bottom());
            if scroll.offset() != offset
            {
                scroll.set_offset(offset);
                window.on_next_frame(|window, _| window.refresh());
            }
        })
    }
}

impl Area
{
    /// @brief 등록 전 표의 접근성 이름과 칸 식별자는 유지하고 동시 등록 요약에는 조작을 덧붙이지 않는다.
    pub(in crate::result_view::import) fn render(
        self, draft: &Draft, headers: &[&'static str], rows: Vec<(String, Vec<String>)>,
        available: Option<Pixels>, cx: Option<&mut Context<Workspace>>,
    ) -> Div
    {
        let (id, title, reader, start, width) = match self
        {
            Self::Ports => ("touchstone-port-table", "검토한 포트 조건", &draft.ports, 0, 540.),
            Self::Samples => ("touchstone-preview-table", "가져오기 전 복소 표본과 주파수", &draft.samples,
                draft.samples.page(), 105. * headers.len() as f32),
        };
        let viewport = div().id(format!("{id}-viewport")).w_full().min_w_0().overflow_x_scroll();
        let frame = div().min_w_0().flex().flex_col().gap_1();
        let position = reader.position;
        let active = rows.get(position.row - start).and_then(|(_, values)| values.get(position.column));
        let (Some(cx), Some(value)) = (cx, active) else
        {
            let table = crate::result_view::table(id, title, headers, rows);
            return frame.child(viewport.child(table.w_full().min_w(px(width))));
        };
        let row_name = match self
        {
            Self::Ports => format!("P{}", position.row + 1),
            Self::Samples => format!("{} · 표본 {}번", draft.channel_name(), position.row + 1),
        };
        let selected = format!("{row_name} · {} · {value}", headers[position.column]);
        let token = draft.command;
        // 주파수와 실수·허수의 마지막 자리가 다음 줄로 떨어지지 않게 짧은 상태 열의 여백을 쓴다.
        let spans: &[u16] = match self
        {
            Self::Samples if headers.len() == super::SAMPLE_COLUMNS => &[7, 7, 7, 8, 3, 5],
            _ => &[],
        };
        let table = table_with_cells(id, title, headers, spans, rows, |row, line|
        {
            line.when(row + start == position.row, |line| reader.reveal(line))
        }, |row, column, cell: Stateful<Div>|
        {
            let point = Position { row: row + start, column };
            let cell = if point == position
            {
                cell.bg(rgb(0x154e87)).text_color(rgb(0xffffff)).aria_selected(true)
            }
            else
            {
                cell.hover(|style| style.bg(rgb(0xe0eefe)))
            };
            cell.cursor_pointer()
                .on_click(cx.listener(move |workspace, _, window, cx|
                {
                    let action = Move::Click(point);
                    let scroll = workspace.scroll.clone();
                    if let Some(handle) = workspace.update_results(|view, _| self.select(view, token, action, &scroll)).flatten()
                    {
                        handle.focus(window, cx);
                        cx.notify();
                    }
                }))
        });
        frame.child(status(format!("{id}-selection"), selected).text_color(rgb(0x154e87)))
            .child(div().text_xs().text_color(rgb(0x465a70)).child("← → 열 이동 · ↑ ↓ 행 이동 · Home 첫 열 · End 끝 열"))
            .child(viewport.track_scroll(&reader.scroll).max_h(grid_height(available)).overflow_scroll()
                .child(table.w_full().min_w(px(width))))
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 도크를 뺀 짧은 창에서도 선택한 표본 한 행을 남기고 포트표 높이는 유지한다.
    #[test]
    fn sample_viewport_reserves_space_for_navigation()
    {
        assert_eq!(grid_height(Some(px(303.))), px(105.));
        assert_eq!(grid_height(Some(px(360.))), px(162.));
        assert_eq!(grid_height(Some(px(120.))), px(105.));
        assert_eq!(grid_height(Some(px(800.))), px(250.));
        assert_eq!(grid_height(None), px(250.));
    }

    /// @brief 가로로 넘친 쪽과 이미 읽을 수 있는 칸, 화면보다 큰 칸을 구분한다.
    #[test]
    fn reveal_only_clipped_part()
    {
        let delta = |a, b| shift(px(4.), px(500.), px(a), px(b));
        assert_eq!(delta(32., 122.), px(0.));
        assert_eq!(delta(-12., 78.), px(16.));
        assert_eq!(delta(440., 540.), px(-40.));
        assert_eq!(delta(10., 700.), px(-6.));
    }
}
