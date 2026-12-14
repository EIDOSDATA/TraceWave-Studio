//! @brief 읽기 전용 결과표와 칸을 선택할 수 있는 검토표의 행과 접근성 식별자를 공유한다.

use gpui::{Div, Role, Stateful, div, prelude::*, rgb};

/// @brief 동일한 폭의 열로 결과표를 만든다.
pub(super) fn table(
    id: &'static str, title: &'static str, columns: &[&'static str], rows: Vec<(String, Vec<String>)>,
) -> Stateful<Div>
{
    table_with_spans(id,title,columns,&[],rows)
}

/// @brief 열마다 서로 다른 비율을 적용해 긴 조건과 수치를 나란히 배치한다.
pub(crate) fn table_with_spans(
    id: &'static str, title: &'static str, columns: &[&'static str], spans: &[u16], rows: Vec<(String, Vec<String>)>,
) -> Stateful<Div>
{
    table_with_cells(id, title, columns, spans, rows, |_, row| row, |_, _, cell| cell)
}

/// @brief 행의 배치 관찰과 각 칸의 선택 동작을 표별로 연결한다.
pub(crate) fn table_with_cells(
    id: &'static str, title: &'static str, columns: &[&'static str], spans: &[u16], rows: Vec<(String, Vec<String>)>,
    row_style: impl Fn(usize, Div) -> Div,
    mut cell_style: impl FnMut(usize, usize, Stateful<Div>) -> Stateful<Div>,
) -> Stateful<Div>
{
    let span = |index| spans.get(index).copied().unwrap_or(1);
    let width = (0..columns.len()).map(span).sum();
    let header = div().id(format!("{id}-header")).role(Role::Row).aria_row_index(0)
        .grid().grid_cols(width).gap_2().px_2().py_1().bg(rgb(0xe8edf4))
        .children(columns.iter().copied().enumerate().map(|(index, text)|
        {
            div().id(format!("{id}-header-{index}")).col_span(span(index)).role(Role::ColumnHeader).aria_column_index(index)
                .aria_label(text).child(text)
        }));
    div().id(id).accessibility_id(id).role(Role::Table)
        .aria_label(title).aria_row_count(rows.len() + 1).aria_column_count(columns.len())
        .text_sm().border_1().border_color(rgb(0xd0d8e3)).child(header)
        .children(rows.into_iter().enumerate().map(|(index, (id, cells))|
        {
            let background = if index % 2 == 0
            {
                0xffffff
            }
            else
            {
                0xf4f6f9
            };
            row_style(index, div()).id(id.clone()).accessibility_id(id.clone()).role(Role::Row).aria_row_index(index + 1)
                .grid().grid_cols(width).gap_2().px_2().py_1().bg(rgb(background))
                .children(cells.into_iter().enumerate().map(|(column, text)|
                {
                    let key = format!("{id}-{column}");
                    let cell = div().id(key.clone()).col_span(span(column)).accessibility_id(key)
                        .role(Role::Cell).aria_column_index(column).aria_label(text.clone()).child(text);
                    cell_style(index, column, cell)
                }))
        }))
}
