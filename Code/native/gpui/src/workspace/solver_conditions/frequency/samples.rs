//! @brief 직접 지정한 주파수 표본의 번호와 저장값, 환산값을 한 행으로 선택한다.

use super::{FrequencyView, PAGE, Value, Workspace, control, ghz, label, rows, shown};
use super::super::{Pane, Section, uuid};
use crate::result_view::table_with_cells;
use gpui::{AccessibleAction, Context, Div, KeyDownEvent, Role, Stateful, div, prelude::*, rgb};
use navigation::{Command, Source};
use uuid::Uuid;

pub(super) use focus::RowFocus;

mod focus;
mod navigation;
#[cfg(test)]
mod tests;

/// @brief 선택한 저장 순번과 현재 표에만 유효한 명령 식별자다.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Cursor
{
    index: usize,
    token: Uuid,
}

impl Cursor
{
    /// @brief 탭을 떠나도 사용자가 선택한 순번은 그대로 두고 표시된 명령의 유효 기간만 끝낸다.
    pub(super) fn renew(self) -> Self
    {
        Self::new(self.index)
    }
}

impl FrequencyView
{
    /// @brief 표본이 있는 조건만 탐색할 수 있다. 원문과 표시용 단위 변환을 분리한다.
    pub(super) fn samples(&self, condition: &Value, points: &[Value], cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let total = points.len();
        let start = self.cursor.start();
        let stop = (start + PAGE).min(total);
        let page = if stop == start + 1
        {
            stop.to_string()
        }
        else
        {
            format!("{}–{stop}", start + 1)
        };
        let panel = div().id("solver-frequency-direct-points").anchor_scroll(Some(self.anchor.clone())).flex().flex_col().gap_2();
        let Some(id) = uuid(&condition["id"]).filter(|_| self.cursor.index < total) else
        {
            return panel.child(label("solver-frequency-unavailable", "표본을 확인하려면 해석 조건을 다시 선택하세요.".to_owned()));
        };
        let source = Source { condition: id, cursor: self.cursor, total };
        let data = points[start..stop].iter().enumerate().map(|(index, point)|
        {
            let number = start + index + 1;
            (format!("solver-frequency-point-{number}"), vec![number.to_string(), shown(point, ""), ghz(point)])
        }).collect();
        let controls = div().id("solver-frequency-page-controls").role(Role::Group).aria_label("명시 직접 표본 페이지")
            .flex().items_center().flex_wrap().gap_2()
            .child(label("solver-frequency-page", format!("{page}번 · 총 {total}개")))
            .when(start > 0, |bar| bar.child(self.page_button(false, source, cx)))
            .when(stop < total, |bar| bar.child(self.page_button(true, source, cx)))
            .child(label("solver-frequency-keys", "↑ ↓ 표본 이동 · Page Up과 Page Down으로 쪽 이동".to_owned()));
        let table = table_with_cells("solver-frequency-points", "명시 직접 표본", &["번호", "저장 원문 (Hz)", "GHz"],
            &[1, 3, 2], data,
            |row, line| self.entries.track(start + row, line),
            |row, column, cell|
            {
                let index = start + row;
                let selected = index == self.cursor.index;
                let action = cx.listener(move |view, _: &(), window, cx|
                {
                    view.select_frequency_sample(source, Command::Row(index), window, cx);
                });
                let cell = cell.cursor_pointer()
                    .on_click(cx.listener(move |view, _, window, cx|
                    {
                        view.select_frequency_sample(source, Command::Row(index), window, cx);
                    }))
                    .on_a11y_action(AccessibleAction::Click, move |_, window, cx| action(&(), window, cx))
                    .when(selected, |cell| cell.aria_selected(true).bg(rgb(0xdcecff)).text_color(rgb(0x123f71)))
                    .when(!selected, |cell| cell.hover(|style| style.bg(rgb(0xe8f1fb))));
                if column != 0
                {
                    return cell;
                }
                let point = &points[index];
                let state = if selected
                {
                    " · 선택됨"
                }
                else
                {
                    ""
                };
                let name = format!("{}번 · {} Hz · {} GHz{state}", index + 1, shown(point, ""), ghz(point));
                cell.track_focus(&self.entries.handle(index).tab_stop(selected))
                    .aria_label(name).flex().items_center().gap_1()
                    .when(selected, |cell| cell.bg(rgb(0x154e87)).text_color(rgb(0xffffff)).child("선택"))
                    .focus(|style| style.bg(rgb(0x0c3563)).text_color(rgb(0xffffff)).underline())
                    .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
                    {
                        if let Some(command) = source.key(index, &event.keystroke)
                        {
                            cx.stop_propagation();
                            view.select_frequency_sample(source, command, window, cx);
                        }
                    }))
            });
        panel.child(div().id(format!("solver-frequency-position-{}", self.cursor.token))
            .flex().flex_col().gap_2().child(controls).child(table))
    }

    /// @brief 포인터와 접근성 실행 명령 모두 같은 페이지와 선택 상태를 검사한다.
    fn page_button(&self, forward: bool, source: Source, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let (button, command) = if forward
        {
            (control("solver-frequency-next", "다음 표본", 45).track_focus(&self.next), Command::Next)
        }
        else
        {
            (control("solver-frequency-prev", "이전 표본", 44).track_focus(&self.previous), Command::Previous)
        };
        let action = cx.listener(move |view, _: &(), window, cx|
        {
            view.select_frequency_sample(source, command, window, cx);
        });
        button.on_click(cx.listener(move |view, _, window, cx|
        {
            view.select_frequency_sample(source, command, window, cx);
        })).on_a11y_action(AccessibleAction::Click, move |_, window, cx| action(&(), window, cx))
    }
}
