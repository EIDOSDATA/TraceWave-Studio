//! @brief 구성 표의 기본 층을 선택해 단면도와 같은 층의 두께와 높이를 확인한다.

use super::model::rows;
use super::section::interval;
use super::selection::{Comparison, Place, values};
use super::{StackEditor, Workspace};
use crate::workspace::{label, section_title};
use gpui::{Context, Div, Role, Stateful, div, prelude::*, rgb};
use serde_json::Value;

/// @brief 단면과 표의 단추는 선택 상태를 색에만 의존하지 않고 읽어 준다.
pub(super) fn choice_name(name: &str, selected: bool) -> String
{
    if selected
    {
        format!("{name} · 선택됨")
    }
    else
    {
        format!("{name} · 층 선택")
    }
}

/// @brief 저장한 층명, 재료와 단면을 코어가 제공한 순서와 단위로 대조한다.
pub(super) fn table(editor: &StackEditor, comparison: &Comparison, cx: &mut Context<Workspace>) -> Div
{
    let stack = &editor.source.report["stack_review"];
    let layers = rows(&stack["rows"]);
    let surfaces = rows(&stack["surfaces"]);
    let mut table = div().id("stack-layer-table").accessibility_id("stack-layer-table")
        .role(Role::Table).aria_label("기본 적층의 두께와 Z 범위 (mm)")
        .aria_row_count(layers.len() + 1).aria_column_count(4)
        .w_full().flex().flex_col()
        .child(row("header", ["층", "재료", "두께", "Z 범위"].map(str::to_owned), true));
    for (index, layer) in layers.iter().enumerate()
    {
        table = table.child(layer_row(index, layer, editor, comparison, cx));
    }
    div().w_full().flex().flex_col().gap_1()
        .child(section_title("구성 층 (mm)"))
        .child(table)
        .children(surfaces.iter().enumerate().map(|(index, layer)|
        {
            let name = layer["name"].as_str().unwrap_or("미정");
            let limits = &layer["interval_si"];
            let range = interval(&limits[0], &limits[1]);
            label(format!("stack-surface-{index}"), format!("표면층 {name} · Z {range}"))
        }))
}

/// @brief 행의 어느 열을 눌러도 같은 층으로 이동하고 키보드에서는 첫 열의 단추 한 곳만 방문한다.
fn layer_row(index: usize, layer: &Value, editor: &StackEditor, comparison: &Comparison, cx: &mut Context<Workspace>) -> Div
{
    let cells = values(&editor.source, layer);
    let key = index.to_string();
    let Some(entry) = editor.selection.entry(layer) else
    {
        return div().child(row(&key, cells, false));
    };
    let id = entry.id;
    let selected = editor.selection.selected(id);
    let handle = entry.table.focus.clone();
    let row_handle = handle.clone();
    let title = choice_name(&cells.join(" · "), selected);
    let mut line = frame(&key, &title).aria_selected(selected)
        .cursor_pointer().hover(|style| style.bg(rgb(0xe8eff7)))
        .when(selected, |line| line.bg(rgb(0xdceaf8)).border_color(rgb(0x125ba3)))
        .on_click(cx.listener(move |view, _, window, cx|
        {
            view.pick_stack_layer(id, &row_handle, Place::Table, window, cx);
        }));
    let pick = div().id(format!("stack-pick-row-{index}")).accessibility_id(format!("stack-pick-row-{index}"))
        .role(Role::Button).aria_label(title).track_focus(&handle)
        .w_full().text_sm().text_color(rgb(0x183f67)).border_1().border_color(gpui::rgba(0x00000000))
        .focus(|style| style.border_color(rgb(0x125ba3)).underline())
        .on_mouse_down(gpui::MouseButton::Left, |_, window, _|
        {
            // @brief 한글 조합을 확인한 뒤 선택이 허용된 경우에만 초점을 넘긴다.
            window.prevent_default();
        })
        .child(if selected
        {
            format!("✓ {}", cells[0])
        }
        else
        {
            cells[0].clone()
        })
        .on_click(cx.listener(move |view, _, window, cx|
        {
            cx.stop_propagation();
            view.pick_stack_layer(id, &handle, Place::Table, window, cx);
        }));
    line = line.child(div().id(format!("stack-cell-{key}-0")).accessibility_id(format!("stack-cell-{key}-0"))
        .role(Role::Cell).aria_label(cells[0].clone()).aria_value(cells[0].clone()).flex_1().min_w_0().child(pick));
    for (column, value) in cells.into_iter().enumerate().skip(1)
    {
        line = line.child(cell(&key, column, value, Role::Cell));
    }
    comparison.track(entry, Place::Table, line)
}

/// @brief 표의 머리글과 선택하지 못하는 행도 같은 열 너비로 정렬한다.
fn row(key: &str, cells: [String; 4], header: bool) -> Stateful<Div>
{
    let role = if header
    {
        Role::ColumnHeader
    }
    else
    {
        Role::Cell
    };
    frame(key, &cells.join(" · ")).when(header, |line| line.bg(rgb(0xe8eff7)))
        .children(cells.into_iter().enumerate().map(|(column, value)| cell(key, column, value, role)))
}

/// @brief 읽기 전용 셀의 원래 접근성 식별자와 전체 텍스트를 유지한다.
fn cell(key: &str, column: usize, value: String, role: Role) -> Stateful<Div>
{
    label(format!("stack-cell-{key}-{column}"), value.clone()).role(role).aria_label(value)
        .flex_1().min_w_0()
}

/// @brief 행별로 선택 이름과 네 열을 함께 읽을 수 있도록 한다.
fn frame(key: &str, title: &str) -> Stateful<Div>
{
    div().id(format!("stack-row-{key}")).accessibility_id(format!("stack-row-{key}"))
        .role(Role::Row).aria_label(title.to_owned())
        .w_full().flex().items_start().gap_1().p_1().border_b_1().border_color(rgb(0xd0d8e3))
}
