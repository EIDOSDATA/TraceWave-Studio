//! @brief 드릴 행을 선택하고 그 객체의 관통 범위와 제조 파일에서 읽을 수 있는 값을 대조한다.

use super::{OutputView, PAGE, Value, Workspace, cam::mm, position, rows, values};
use crate::workspace::{control_frame_base, label, section_title};
use gpui::{Context, Div, Role, div, prelude::*, rgb};

/// @brief 비도금 파일의 확장자가 한 글자만 다음 줄로 넘어가지 않도록 파일 칸에 폭을 더 준다.
fn columns(cells: [Div; 5]) -> Div
{
    div().min_w_0().w_full().grid().grid_cols(24).gap_1().items_center()
        .children(cells.into_iter().zip([6, 4, 5, 5, 4]).map(|(cell, span)|
        {
            cell.min_w_0().col_span(span)
        }))
}

/// @brief 선택한 행 아래에 관통 방향과 원본 도금, 실제 파일의 좌표 및 전층 생성 여부를 함께 표시한다.
fn selected_details(row: &Value, can_build: bool) -> Div
{
    let status = if can_build { "전층 묶음 생성 전" } else { "전층 묶음 생성 차단" };
    div().min_w_0().w_full().flex().flex_col().px_2().py_1().bg(rgb(0xf0f5fc))
        .child(div().flex().flex_wrap().items_center().justify_between().gap_x_2()
            .child(label("pcb-drill-range", values::span(row)).text_xs())
            .child(label("pcb-drill-inline-wall", values::wall(row)).text_xs()))
        .child(label("pcb-drill-route", values::path(row)).text_xs().text_color(rgb(0x133d72)))
        .child(label("pcb-drill-mode", format!("XNC와 Excellon · 기판 원점 · mm · 도금별 분리 · {status}")).text_xs()
            .when(!can_build, |line| line.bg(rgb(0xffefed)).text_color(rgb(0x91251e))))
}

impl OutputView
{
    /// @brief 선택한 가공 조건은 행과 함께 표시하고 원본 식별자와 파일 역할은 속성에서도 읽는다.
    pub(in crate::output_view::pcb) fn drill_rows(&self, cx: &mut Context<Workspace>) -> Div
    {
        let drills = rows(&self.preview["desktop_cam"]["drills"]);
        let total = drills.len();
        let heading = div().flex().flex_wrap().items_center().gap_2()
            .child(section_title("드릴 교환"))
            .child(label("pcb-drill-heading", "행을 선택해 공구 지름과 완성 치수, 도금 두께를 비교하세요.".to_owned()));
        let mut panel = div().w_full().min_w_0().flex().flex_col().gap_1().child(heading);
        let Some(current) = position(drills, self.pcb.drill.page.selected) else
        {
            return panel.child(label("pcb-drill-empty", "고정 원본에 드릴 객체가 없습니다.".to_owned()));
        };
        let start = current / PAGE * PAGE;
        let mut table = div().id("pcb-drill-table").accessibility_id("pcb-drill-table")
            .role(Role::Group).aria_label("드릴 원본과 형식 검토").w_full().min_w_0()
            .flex().flex_col().border_1().border_color(rgb(0xd5deea))
            .child(div().px_2().py_1().bg(rgb(0xe8edf4)).child(columns(
                ["원본 객체", "도금", "공구·완성 치수", "출력 파일", "검토"].map(|heading| div().child(heading)))));
        for (index, row) in drills.iter().enumerate().skip(start).take(PAGE)
        {
            let mut name = values::description(row);
            if index == current
            {
                name.push_str(" · 선택됨");
            }
            let file = row["output"]["file"].as_str().unwrap_or("미확정");
            let object = row["name"].as_str().unwrap_or("홀");
            let title = if index == current
            {
                format!("선택 · {object}")
            }
            else
            {
                object.to_owned()
            };
            let cells = [
                div().child(title),
                div().child(values::plating(row)),
                div().flex().flex_wrap().gap_x_2()
                    .children(values::dimensions(row).into_iter().map(|field| div().min_w_0().child(field))),
                div().child(file.to_owned()),
                div().child(values::check(row)),
            ];
            let button = control_frame_base(format!("pcb-drill-row-{index}"), name, 188 + (index % PAGE) as isize)
                .min_w_0().w_full().border_1().border_color(rgb(0xe4e9f0)).py_1().text_sm()
                .when(index == current, |cell| cell.bg(rgb(0xe7f1ff)))
                .hover(|cell| cell.bg(rgb(0xf1f4f8)))
                .focus(|cell| cell.border_color(rgb(0x1464ce)).bg(rgb(0xd3e6ff)))
                .child(columns(cells));
            let select = self.drill_action(button, index, cx);
            let focus = &self.pcb.drill.items[index % PAGE];
            let entry = div().min_w_0().w_full().flex().flex_col()
                .child(select.track_focus(&focus.handle()))
                .when(index == current, |entry| entry.child(selected_details(row, self.preview["can_build"] == true)));
            table = table.child(focus.track_input(entry));
        }
        let pth = drills.iter().filter(|row| row["plating"] == "plated").count();
        let npth = drills.iter().filter(|row| row["plating"] == "unplated").count();
        let slots = drills.iter().filter(|row| row["kind"] == "capsule").count();
        let unknown = drills.iter().filter(|row| !row["tool_diameter_mm"].is_number()).count();
        let visit = self.visit.id();
        let page = self.pcb.drill.page.id;
        let controls = div().id(format!("pcb-drill-controls-{visit}-{page}"))
            .min_w_0().w_full().flex().flex_col().gap_2().child(table)
            .when(total > PAGE, |group| group.child(self.drill_pages(start, total, cx)));
        panel = panel.child(controls)
            .child(label("pcb-drill-count", format!(
                "드릴 {total}개 · PTH {pth}개 · NPTH {npth}개 · 슬롯 {slots}개 · 공구 미정 {unknown}개")));
        panel.child(label("pcb-drill-dimensions",
            "XNC에 완성 지름과 슬롯 폭을 기록합니다. 원본의 공구 지름과 도금 두께는 조건 파일에 보존합니다.".to_owned())
            .p_2().bg(rgb(0xfff6e8)))
    }

    /// @brief 작업대에서 선택한 원본 수치와 출력용으로 양자화한 완성 치수를 분리한다.
    pub(in crate::output_view::pcb) fn drill_basis(&self) -> Div
    {
        let drills = rows(&self.preview["desktop_cam"]["drills"]);
        let Some(index) = position(drills, self.pcb.drill.page.selected) else
        {
            return div();
        };
        let row = &drills[index];
        let name = row["name"].as_str().unwrap_or("홀");
        let id = row["id"].as_str().unwrap_or("식별자 미기록");
        div().min_w_0().flex().flex_col().gap_1()
            .child(section_title("선택한 드릴").text_sm().p_2().bg(rgb(0xf4f7fb)))
            .child(label("pcb-drill-selected", format!("{name} · {}", values::plating(row))))
            .child(label("pcb-drill-tool", format!("원본 공구 지름 {}", mm(&row["tool_diameter_mm"]))))
            .child(label("pcb-drill-finished", values::finished(row)))
            .child(label("pcb-drill-wall", values::wall(row)))
            .child(label("pcb-drill-file", values::destination(row)))
            .child(label("pcb-drill-source-id", format!("원본 객체 {id}")))
            .child(label("pcb-drill-scope",
                "개별 XNC만 읽으면 공구 지름과 도금 두께는 미정입니다. 파일 형식 검수와 가공 승인은 별도입니다.".to_owned()))
    }
}
