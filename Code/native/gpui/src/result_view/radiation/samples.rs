//! @brief 편파 표본의 각 성분을 단위와 함께 배치하고 선택 방향을 강조한다.

use gpui::{Context, Div, FontWeight, Pixels, Role, div, prelude::*, px, rgb};
use std::ops::Range;

use super::{RadiationView, Tab, Workspace, polarization_row};

const HEADINGS: [&str; 6] = ["φ", "Eθ", "Eφ", "RHCP", "LHCP", "축비·상대 위상"];

/// @brief 좁은 창에서 지수가 잘리지 않도록 열 이름과 복소값을 한 묶음으로 줄바꿈한다.
pub(super) fn render(table: &RadiationView, range: Range<usize>, height: Option<Pixels>, cx: &mut Context<Workspace>) -> Div
{
    let page = &table.page;
    // 스크롤 한계에는 테두리가 포함되지 않는다. 별도 외곽선 안에서 마지막 행의 아래 끝까지 이동한다.
    let rows = div().id("radiation-samples").accessibility_id("radiation-samples").role(Role::Table)
        .aria_label("원거리장 편파 표").aria_row_count(range.len()).aria_column_count(HEADINGS.len())
        .max_h(height.unwrap_or(px(400.)) - px(2.)).overflow_y_scroll().track_scroll(&table.rows_scroll)
        .w_full().min_w_0().flex().flex_col()
        .children(range.enumerate().map(|(row, index)|
        {
            let (id, cells) = polarization_row(page, index);
            let selected = index == table.selected_phi;
            let prefix = match selected
            {
                true => "선택됨 · ",
                false => "",
            };
            let label = format!("{prefix}φ {} · {}", cells[0], cells[5]);
            let pin = page["pin"].clone();
            let frequency = page["frequency_index"].as_u64();
            let theta = page["theta_offset"].as_u64();
            let line = div().id(id.clone()).accessibility_id(id.clone()).role(Role::Row).aria_row_index(row)
                .aria_label(label).cursor_pointer()
                .flex_none().flex().flex_wrap().gap_2().p_2()
                .when(height.is_some(), |line| line.py_1().gap_y_1())
                .border_l_2().border_color(rgb(0xd0d8e3))
                .when(row % 2 == 1, |line| line.bg(rgb(0xf5f7fa)))
                .when(selected, |line| line.bg(rgb(0xe7f1ff)).border_color(rgb(0x1464ce)))
                .children(cells.into_iter().enumerate().map(|(column, text)|
                {
                    let key = format!("{id}-{column}");
                    let heading = if selected && column == 0
                    {
                        "φ · 선택됨"
                    }
                    else
                    {
                        HEADINGS[column]
                    };
                    div().id(key.clone()).accessibility_id(key).role(Role::Cell).aria_column_index(column)
                        .aria_label(text.clone()).flex_1().min_w(px(146.)).flex().flex_col().text_sm()
                        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0x40587a)).child(heading))
                        .child(text)
                }));
            table.visit.command(line, cx, move |view, _|
            {
                if view.tab != Tab::Polarization || view.detail["pin"] != pin
                    || Some(view.frequency as u64) != frequency || Some(view.radiation.theta as u64) != theta
                    || !view.radiation.page["phi_deg"][index].is_number()
                {
                    return None;
                }
                view.radiation.select_phi(index);
                view.radiation.table_handle()
            })
        }));
    div().w_full().min_w_0().flex().flex_col().border_1().border_color(rgb(0xd0d8e3)).child(rows)
}
