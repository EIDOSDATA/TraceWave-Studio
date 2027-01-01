//! @brief 계획과 게시 기록을 동일한 네 열로 표시하고 원래 접근성 식별자를 유지한다.

use super::*;

pub(super) struct Row
{
    pub(super) id: String,
    pub(super) description: String,
    pub(super) cells: [String; 4],
}

/// @brief 원본 이름의 접근성 설명에는 다른 열과 나뉜 값도 함께 제공한다.
fn row(
    index: usize, entry: Row, selected: bool,
    first: &mut impl FnMut(usize, Stateful<Div>, &str) -> Div,
) -> Stateful<Div>
{
    let Row {id, description, cells} = entry;
    div().id(format!("{id}-row")).role(Role::Row).aria_row_index(index + 1)
        .min_w_0().grid().grid_cols(12).items_center().gap_1().px_2().py_1()
        .when(index % 2 == 1, |line| line.bg(rgb(0xf4f7fb)))
        .when(selected, |line| line.bg(rgb(0xe7f1ff)).aria_selected(true))
        .children(cells.into_iter().zip([3,4,3,2]).enumerate().map(|(column,(text,span))|
        {
            let key = if column == 0 { id.clone() } else { format!("{id}-cell-{column}") };
            let name = if column == 0 { description.clone() } else { text.clone() };
            let cell = div().id(key.clone()).accessibility_id(key).role(Role::Cell).aria_column_index(column)
                .min_w_0().aria_label(name).child(text);
            if column == 0
            {
                return first(index, cell, &description).col_span(span);
            }
            div().min_w_0().col_span(span).child(cell)
        }))
}

/// @brief 짧은 검토와 전체 파일 목록에서 실제 행 수를 접근성 트리에 제공한다.
pub(super) fn render(id: &'static str, title: &'static str, entries: Vec<Row>) -> Stateful<Div>
{
    render_rows(id, title, entries, None, |_, cell, _| div().min_w_0().child(cell))
}

/// @brief 보존 기록은 읽기 전용으로 두고 현재 검토에서만 파일 이름에 이동 동작을 연결한다.
pub(super) fn render_rows(
    id: &'static str, title: &'static str, entries: Vec<Row>, selection: Option<(usize, &FocusTarget)>,
    mut first: impl FnMut(usize, Stateful<Div>, &str) -> Div,
) -> Stateful<Div>
{
    let header = ["포함 파일","역할과 극성","생성 여부와 해시","검수 근거"];
    let selected = selection.map(|(index, _)| index);
    let mut table = div().id(id).accessibility_id(id).role(Role::Table).aria_label(title)
        .aria_column_count(4).aria_row_count(entries.len() + 1)
        .w_full().min_w_0().border_1().border_color(rgb(0xd5deea)).text_sm()
        .child(div().id(format!("{id}-header")).role(Role::Row).aria_row_index(0)
            .grid().grid_cols(12).items_center().gap_1().px_2().py_1().bg(rgb(0xe8edf4))
            .children(header.into_iter().zip([3,4,3,2]).enumerate().map(|(index,(text,span))|
            {
                div().id(format!("{id}-header-{index}")).role(Role::ColumnHeader)
                    .aria_column_index(index).aria_label(text).min_w_0().col_span(span).child(text)
            })));
    let mut rows = entries.into_iter().enumerate().map(|(index, entry)|
    {
        row(index, entry, selected == Some(index), &mut first)
    });
    if let Some((index, focus)) = selection
    {
        // 표시 층에 도달하면 앞선 파일도 바로 누를 수 있게 한다. 넘칠 때는 현재 행을 먼저 노출한다.
        let group = div().w_full().min_w_0().children(rows.by_ref().take(index + 1));
        table = table.child(focus.track_trailing_preview(group));
    }
    table.children(rows)
}
