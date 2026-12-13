//! @brief 편파 표본의 각 성분을 단위와 함께 배치하고 선택 방향을 강조한다.

use gpui::{Div, FontWeight, Role, Stateful, div, prelude::*, px, rgb};
use serde_json::Value;
use std::ops::Range;

use super::polarization_row;

const HEADINGS: [&str; 6] = ["φ", "Eθ", "Eφ", "RHCP", "LHCP", "축비 / 상대 위상"];

/// @brief 좁은 창에서 지수가 잘리지 않도록 열 이름과 복소값을 한 묶음으로 줄바꿈한다.
pub(super) fn render(page: &Value, range: Range<usize>, selected: usize) -> Stateful<Div>
{
    div().id("radiation-samples").accessibility_id("radiation-samples").role(Role::Table)
        .aria_label("원거리장 편파 표").aria_row_count(range.len()).aria_column_count(HEADINGS.len())
        .w_full().min_w_0().flex().flex_col().border_1().border_color(rgb(0xd0d8e3))
        .children(range.enumerate().map(|(row, index)|
        {
            let (id, cells) = polarization_row(page, index);
            let selected = index == selected;
            div().id(id.clone()).accessibility_id(id.clone()).role(Role::Row).aria_row_index(row)
                .flex().flex_wrap().gap_2().p_2().border_l_2().border_color(rgb(0xd0d8e3))
                .when(row % 2 == 1, |line| line.bg(rgb(0xf5f7fa)))
                .when(selected, |line| line.bg(rgb(0xe7f1ff)).border_color(rgb(0x1464ce)))
                .children(cells.into_iter().enumerate().map(|(column, text)|
                {
                    let key = format!("{id}-{column}");
                    div().id(key.clone()).accessibility_id(key).role(Role::Cell).aria_column_index(column)
                        .aria_label(text.clone()).flex_1().min_w(px(146.)).flex().flex_col().text_sm()
                        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0x40587a)).child(HEADINGS[column]))
                        .child(text)
                }))
        }))
}
