//! @brief 회로 소자의 연결·실장·표시 단위를 선택하며 원본의 이름과 수량을 유지한다.

use super::{CONNECTIONS, Element, STATES, Workspace, change_unit, component, connection_name, discard, state_name, status};
use crate::result_view::workbench::command;
use crate::workspace::named_control;
use gpui::{Context, Div, Stateful, div, prelude::*, rgb};
use serde_json::json;
use uuid::Uuid;

/// @brief 앞 소자를 삭제한 뒤에도 입력의 고정 번호와 현재 연결 순서를 함께 식별한다.
pub(super) fn component_label(index: usize, position: usize) -> String
{
    let label = format!("{}번 소자", position + 1);
    if index == position
    {
        label
    }
    else
    {
        format!("순서 {} · {label}", index + 1)
    }
}

/// @brief 선택된 표시 단위와 연결·실장 상태를 문구 외에 배경으로도 구별한다.
fn part_control(id: String, label: &str, tab: isize, selected: bool) -> Stateful<Div>
{
    named_control(id, label.to_owned(), tab).when(selected, |button| button.bg(rgb(0xdceaf8)))
}

impl Element
{
    /// @brief 편집기의 고정 식별자와 삭제 후 달라질 수 있는 실제 연결 순서를 구별한다.
    pub(super) fn render(&self, index: usize, command_id: Uuid, cx: &mut Context<Workspace>) -> Div
    {
        let position = self.position;
        let target = discard::Target { command: command_id, index, position };
        let base = 100 + 16 * position as isize;
        let kind = self.original["kind"].as_str().unwrap_or_default();
        let units = component(kind).1;
        let label = |text: &str, current: bool|
        {
            let prefix = format!("순서 {} · 소자 {} · {text}", index + 1, position + 1);
            if current
            {
                format!("{prefix} · 선택됨")
            }
            else
            {
                prefix
            }
        };
        let toggles = |field: &'static str, keys: &'static [&'static str], offset: usize,
            name: fn(&str) -> &str, cx: &mut Context<Workspace>|
        {
            keys.iter().enumerate().map(|(i, &choice)|
            {
                let current = self.original[field] == choice;
                let id = format!("matching-element-{position}-{field}-{choice}");
                let tab = offset + i;
                let button = part_control(id, name(choice), base + tab as isize, current)
                    .aria_label(label(name(choice), current));
                self.controls[tab - 2].track(command(button, cx, move |view, _|
                {
                    let draft = view.matching.draft.as_mut()
                        .filter(|draft| draft.active(command_id) && target.current(draft))?;
                    let row = draft.elements.get_mut(index)?;
                    if row.original[field] != choice
                    {
                        row.original[field] = json!(choice);
                        draft.requests.renew();
                        draft.review = None;
                        view.matching.notice = None;
                    }
                    None
                }))
            }).collect::<Vec<_>>()
        };
        let name = format!("순서 {} · 소자 {} · {kind}", index + 1, position + 1);
        let remove = part_control(format!("matching-element-{position}-remove"), "소자 삭제", base + 12, false)
            .aria_label(label("소자 삭제", false))
            .on_click(cx.listener(move |workspace, _, window, cx|
            {
                discard::request(workspace, command_id, Some(target), window, cx);
            }));
        div().w_full().min_w_0().flex().flex_col().gap_1().border_t_1().border_color(rgb(0xd5deea)).pt_2()
            .child(status(format!("matching-element-{position}"), name).text_color(rgb(0x20344c)))
            .child(div().flex().gap_2().child(self.name.render())
                .child(self.value.render().when_some(self.value_alert(index, cx), |field, alert|
                {
                    field.flex().flex_col().gap_1().child(alert)
                })))
            .child(div().flex().flex_wrap().gap_1()
                .children(units.iter().enumerate().map(|(i, &unit)|
                {
                    let current = self.displayed["display_unit"] == unit;
                    let button = part_control(format!("matching-element-{position}-unit-{unit}"), unit,
                        base + 2 + i as isize, current).aria_label(label(&format!("단위 {unit}"), current))
                        .on_click(cx.listener(move |workspace, _, window, cx|
                        {
                            change_unit(workspace, target, unit, window, cx);
                        }));
                    self.controls[i].track(button)
                }))
                .children(toggles("connection", CONNECTIONS, 6, connection_name, cx))
                .children(toggles("state", STATES, 8, state_name, cx))
                .child(self.controls[10].track(remove)))
    }
}
