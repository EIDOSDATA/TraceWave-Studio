//! @brief 성분과 단면을 선택하고 화면의 물리 축 방향을 따라 표본을 이동한다.

use super::{FieldView, PLANES, Workspace};
use crate::result_view::workbench::command;
use crate::workspace::{control, named_control};
use gpui::{Context, Div, Stateful, div, prelude::*, px, rgb};

/// @brief 방향키는 현재 행과 열의 끝에서 멈추며 Home과 End는 표시 범위의 양 끝을 고른다.
pub(super) fn marker_index(current: usize, columns: usize, rows: usize, key: &str) -> Option<usize>
{
    let total = columns.checked_mul(rows)?;
    if current >= total
    {
        return None;
    }
    let u = current % columns;
    let v = current / columns;
    match key
    {
        "left" => Some(current - usize::from(u > 0)),
        "right" => Some(current + usize::from(u + 1 < columns)),
        "up" => Some(current + columns * usize::from(v + 1 < rows)),
        "down" => Some(current - columns * usize::from(v > 0)),
        "home" => Some(0),
        "end" => Some(total - 1),
        _ => None,
    }
}

/// @brief 버튼의 실행 동작을 유지하면서 선택한 성분과 평면을 접근성 이름에도 표시한다.
fn choice(id: String, name: &str, order: isize, selected: bool) -> Stateful<Div>
{
    named_control(id, name.to_owned(), order).rounded(px(2.)).border_color(rgb(0xc0cfde))
        .when(selected, |button| button.aria_label(format!("{name} · 선택됨"))
            .bg(rgb(0xe5eefc)).border_color(rgb(0x1464ce)).text_color(rgb(0x1157b3)))
        .focus(|style| style.border_color(rgb(0x20344c)).bg(rgb(0xd5e7ff)))
}

impl FieldView
{
    pub(super) fn move_marker(&mut self, key: &str) -> bool
    {
        let Some(image) = &self.image else
        {
            return false;
        };
        let Some(next) = marker_index(self.marker, image.u.len(), image.v.len(), key) else
        {
            return false;
        };
        self.set_marker(next);
        true
    }

    /// @brief 같은 성분이나 평면을 다시 눌러도 선택한 단면 번호와 마커를 초기화하지 않는다.
    pub(super) fn selectors(&self, cx: &mut Context<Workspace>) -> Div
    {
        let components = self.components().enumerate().map(|(index, (_, component))|
        {
            let name = component["label"].as_str().unwrap_or("미정");
            let button = choice(format!("field-component-{index}"), name, 60 + index as isize, index == self.component);
            self.components_focus[index].track(command(button, cx, move |view, project|
            {
                let field = &mut view.field;
                if field.component != index || field.image.is_none()
                {
                    field.component = index;
                    field.open_center(project, &view.detail);
                }
                Some(field.components_focus[index].handle())
            }))
        });
        let row = div().flex().flex_wrap().gap_1().children(components);
        let planes = PLANES.into_iter().enumerate().map(|(normal, (id, name))|
        {
            let button = choice(id.to_owned(), name, 66 + normal as isize, normal == self.normal);
            self.normal_focus[normal].track(command(button, cx, move |view, project|
            {
                let field = &mut view.field;
                if field.normal != normal || field.image.is_none()
                {
                    field.normal = normal;
                    field.open_center(project, &view.detail);
                }
                Some(field.normal_focus[normal].handle())
            }))
        });
        div().flex().flex_wrap().items_center().justify_between().gap_2()
            .child(row).child(div().flex().flex_wrap().gap_1().children(planes))
    }

    /// @brief 평행한 단면을 넘길 때는 같은 물리 좌표의 표본을 유지한다.
    pub(super) fn plane_steps(&self, count: usize, cx: &mut Context<Workspace>) -> Div
    {
        let buttons = [("field-plane-prev", "이전 단면"), ("field-plane-next", "다음 단면")];
        let mut row = div().flex().flex_wrap().gap_1();
        for (index, (id, title)) in buttons.into_iter().enumerate()
        {
            let button = control(id, title, 69 + index as isize);
            row = row.child(self.plane_focus[index].track(command(button, cx, move |view, project|
            {
                let field = &mut view.field;
                let marker = field.marker;
                let step = if index == 0 { count - 1 } else { 1 };
                field.plane = (field.plane + step) % count;
                field.read_slice(project, &view.detail);
                if let Some(image) = &field.image
                {
                    field.set_marker(marker.min(image.samples.len() - 1));
                    return Some(field.plane_focus[index].handle());
                }
                field.chart_handle()
            })));
        }
        row
    }

    /// @brief 이전·다음 표본은 행 경계를 넘어 순환하며 실행한 버튼에 초점을 남긴다.
    pub(super) fn marker_steps(&self, total: usize, cx: &mut Context<Workspace>) -> Div
    {
        let request = self.slice_request;
        let buttons = [("field-marker-prev", "이전 표본"), ("field-marker-next", "다음 표본")];
        let mut row = div().flex().flex_wrap().gap_1();
        for (index, (id, title)) in buttons.into_iter().enumerate()
        {
            let button = control(id, title, 72 + index as isize);
            row = row.child(self.marker_focus[index].track(command(button, cx, move |view, _|
            {
                let field = &mut view.field;
                if view.tab != crate::result_view::Tab::Field || field.slice_request != request
                {
                    return None;
                }
                let step = if index == 0 { total - 1 } else { 1 };
                field.set_marker((field.marker + step) % total);
                Some(field.marker_focus[index].handle())
            })));
        }
        row
    }
}
