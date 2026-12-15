//! @brief 서로 다른 편집기에서 같은 순서로 항목과 기존 값, 미적용 입력을 읽는다.

use super::Comparison;
use crate::workspace::label;
use gpui::{Div, Role, Stateful, div, prelude::*, rgb};

/// @brief 화면별 식별자와 단위가 포함된 행 이름을 유지하며 행·열의 읽기 위치를 알린다.
pub(in crate::workspace) fn comparison_table(prefix: &str, title: &str,
    after: &'static str, comparisons: &[Comparison]) -> Stateful<Div>
{
    let headers = [("field", "항목"), ("before", "기존 값"), ("after", after)];
    let header = div().id(format!("{prefix}-header")).role(Role::Row).aria_row_index(0)
        .w_full().grid().grid_cols(3).gap_2().p_2().bg(rgb(0xe8eff7))
        .children(headers.into_iter().enumerate().map(|(index, (id, title))|
        {
            let id = format!("{prefix}-{id}");
            div().id(id.clone()).accessibility_id(id).role(Role::ColumnHeader).aria_column_index(index)
                .aria_label(title).child(title)
        }));
    let id = format!("{prefix}-comparison");
    div().id(id.clone()).accessibility_id(id).role(Role::Table)
        .aria_label(format!("{title} · 기존 값과 {after}"))
        .aria_row_count(comparisons.len() + 1).aria_column_count(3)
        .flex_none().flex().flex_col().gap_1().child(header)
        .children(comparisons.iter().enumerate().map(|(index, (name, previous, current))|
        {
            let id = format!("{prefix}-row-{index}");
            let before = visible(previous);
            let draft = visible(current);
            let cells = [("label", name.as_str()), ("before", before), ("after", draft)];
            div().id(id.clone()).accessibility_id(id).role(Role::Row).aria_row_index(index + 1)
                .aria_label(format!("{name} · 기존 값 {before} · {after} {draft}"))
                .p_2().flex_none().w_full().min_w_0().grid().grid_cols(3).gap_2().border_b_1().border_color(rgb(0xd5deea))
                .children(cells.into_iter().enumerate().map(|(column, (key, text))|
                {
                    label(format!("{name}-{key}"), text.to_owned()).role(Role::Cell).aria_column_index(column)
                        .aria_label(text.to_owned()).min_w_0()
                }))
        }))
}

/// @brief 빈 입력을 사용자가 실제로 입력한 공백이나 미정 선택과 구분한다.
fn visible(value: &str) -> &str
{
    if value.is_empty()
    {
        "빈 입력"
    }
    else
    {
        value
    }
}
