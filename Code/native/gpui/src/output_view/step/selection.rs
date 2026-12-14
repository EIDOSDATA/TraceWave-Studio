//! @brief STEP 형상 검수표의 몸체를 표시 메시와 같은 원본 식별자로 선택한다.

#[cfg(test)]
mod tests;

use super::evidence::{number, validation};
use super::projection::Binding;
use super::{FocusTarget, Mode, StepView, Workspace, command, label, rows, section_title};
use crate::result_view::table_with_cells;
use gpui::{Context, Div, FocusHandle, KeyDownEvent, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use std::collections::BTreeSet;
use uuid::Uuid;

/// @brief 표 안의 키보드 위치와 정투영을 연 최초 행을 구분한다.
pub(super) struct BodyTable
{
    focus: FocusTarget,
    cursor: Option<(Binding, Uuid)>,
    origin: Option<Uuid>,
}

impl BodyTable
{
    /// @brief 몸체 수가 늘어도 검수표는 Tab 순서에서 한 자리만 차지한다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self { focus: FocusTarget::new(189, window, cx), cursor: None, origin: None }
    }

    /// @brief 다른 작업이나 스냅샷의 표 위치를 재사용하지 않는다.
    pub(super) fn reset(&mut self)
    {
        self.cursor = None;
        self.origin = None;
    }

    /// @brief 표에서 연 정투영만 닫을 때의 복귀 위치를 기록한다.
    pub(super) fn remember(&mut self, binding: &Binding, id: Uuid)
    {
        self.cursor = Some((binding.clone(), id));
        self.origin = Some(id);
    }

    /// @brief 입력이 시작된 행으로 키보드 초점을 되돌린다.
    pub(super) fn restore(&mut self) -> Option<FocusHandle>
    {
        let id = self.origin.take()?;
        self.cursor.as_mut()?.1 = id;
        Some(self.focus.handle())
    }

    /// @brief 검토 중인 보고서의 행만 선택하고 행 순서가 달라도 같은 식별자를 찾는다.
    fn cursor(&self, binding: &Binding, ids: &[Uuid]) -> usize
    {
        self.cursor.as_ref().filter(|(record, _)| record == binding)
            .and_then(|(_, id)| ids.iter().position(|value| value == id)).unwrap_or(0)
    }
}

/// @brief 잘못된 식별자와 중복 행은 자동으로 첫 몸체에 대응시키지 않는다.
pub(super) fn identities(bodies: &[Value]) -> Option<Vec<Uuid>>
{
    let mut seen = BTreeSet::new();
    bodies.iter().map(|body|
    {
        let id = Uuid::parse_str(body["id"].as_str()?).ok()?;
        seen.insert(id).then_some(id)
    }).collect()
}

/// @brief 표시 이름이 같아도 다른 몸체의 원본 수치를 읽지 않는다.
fn find_body(bodies: &[Value], id: Uuid) -> Option<&Value>
{
    bodies.iter().find(|body| body["id"].as_str().and_then(|text| Uuid::parse_str(text).ok()) == Some(id))
}

/// @brief 긴 0의 나열만 지수로 줄이고 같은 실수로 복원되는 유효 자릿수를 보존한다.
fn precise(value: &Value) -> String
{
    let original = number(value);
    let Some(amount) = value.as_f64().filter(|amount| amount.is_finite()) else
    {
        return original;
    };
    let scientific = format!("{amount:e}");
    if original.len() > 12 && scientific.len() < original.len()
    {
        return scientific;
    }
    original
}

/// @brief 오른쪽 속성에는 선택한 한 몸체의 반올림 전 수치와 단위를 표시한다.
pub(super) fn properties(body: &Value) -> Div
{
    let name = body["label"].as_str().unwrap_or("원본 이름 미기록");
    let id = body["id"].as_str().unwrap_or("미기록");
    let mut panel = div().min_w_0().w_full().flex().flex_col().gap_1()
        .border_l_2().border_color(rgb(0x1464ce)).bg(rgb(0xf0f5fc)).p_2()
        .child(section_title("선택한 몸체").text_sm())
        .child(label("output-step-active-name", name.to_owned()).text_color(rgb(0x133d72)))
        .child(label("output-step-active-id", id.to_owned()));
    for (key, field, title, unit) in [
        ("volume", "volume_mm3", "부피", "mm³"),
        ("bounds", "max_bounds_error_mm", "경계 오차", "mm"),
        ("error", "volume_error_mm3", "부피 오차", "mm³"),
    ]
    {
        panel = panel.child(label(format!("output-step-active-{key}"), format!("{title} {} {unit}", precise(&body[field]))));
    }
    panel
}

impl StepView
{
    /// @brief 현재 게시 또는 재수신의 봉인 정보가 일치할 때만 선택을 보여 준다.
    pub(super) fn active_body<'a>(&self, item: &'a Value) -> Option<&'a Value>
    {
        let binding = self.binding.as_ref()?;
        if Binding::from_record(item).as_ref() != Some(binding)
        {
            return None;
        }
        find_body(rows(&validation(item)["bodies"]), self.scene.as_ref()?.selected()?)
    }

    /// @brief 캔버스에서 Enter를 누르면 현재 몸체에 해당하는 검수 행으로 이동한다.
    pub(super) fn selected_row(&mut self) -> Option<FocusHandle>
    {
        let id = self.scene.as_ref()?.selected()?;
        self.table.cursor = Some((self.binding.clone()?, id));
        Some(self.table.focus.handle())
    }

    /// @brief 몸체 이름 한 칸만 키보드 단추로 두고 선택된 행 전체에 강조와 접근성 상태를 준다.
    pub(super) fn measurements(
        &self, item: &Value, entries: Vec<(String, Vec<String>)>, cx: &mut Context<Workspace>,
    ) -> Div
    {
        let bodies = rows(&validation(item)["bodies"]);
        let ids = identities(bodies);
        let record = Binding::from_record(item).zip(ids.as_deref()).filter(|(_, ids)| !ids.is_empty());
        let cursor = record.as_ref().map(|(binding, ids)| self.table.cursor(binding, ids));
        let active = self.active_body(item).map(|body| &body["id"]);
        let table = table_with_cells("output-step-measurements", "STEP 몸체별 형상 확인",
            &["원본 몸체", "솔리드", "부피 mm³", "경계 오차 mm", "부피 오차 mm³"], &[4, 2, 3, 3, 3], entries,
            |index, row|
            {
                if Some(index) == cursor
                {
                    return self.table.focus.track_first_child(row, false);
                }
                row
            },
            |index, column, cell|
            {
                let Some((binding, ids)) = &record else
                {
                    return cell;
                };
                let selected = active == Some(&bodies[index]["id"]);
                let cell = cell.aria_selected(selected).when(selected, |cell|
                {
                    cell.bg(rgb(0xdbeafb)).text_color(rgb(0x153f6e))
                });
                if column != 0
                {
                    return cell;
                }
                let id = ids[index];
                let target = binding.clone();
                let button = cell.role(Role::Button).cursor_pointer().text_color(rgb(0x105598))
                    .border_l_2().pl_1().border_color(rgb(if selected { 0x1464ce } else { 0xd5deea }))
                    .hover(|style| style.bg(rgb(0xeaf1fb)))
                    .focus(|style| style.bg(rgb(0x154e87)).text_color(rgb(0xffffff)))
                    .when(cursor == Some(index), |cell|
                    {
                        let source = binding.clone();
                        cell.track_focus(&self.table.focus.handle()).on_key_down(cx.listener(move |workspace, event, window, cx|
                        {
                            move_cursor(workspace, &source, event, window, cx);
                        }))
                    });
                command(button, cx, move |view, project, _|
                {
                    if view.mode != Mode::Step || Binding::from_record(&view.detail).as_ref() != Some(&target)
                    {
                        return Ok(None);
                    }
                    Ok(Some(view.step.open_projection(&target, &view.detail, Some(id), project)))
                })
            });
        div().w_full().min_w_0().flex().flex_col().gap_1()
            .when(record.is_some(), |panel| panel.child(label("output-step-table-guide",
                "몸체 이름을 선택하면 정투영을 엽니다. 위아래 방향키로 행을 이동하고 Enter로 선택하세요.".to_owned())))
            .child(table)
    }
}

/// @brief 표의 위아래 방향키와 처음·마지막 이동은 화면에 표시한 순서만 사용한다.
fn destination(key: &str, current: usize, count: usize) -> Option<usize>
{
    let last = count.checked_sub(1)?;
    match key
    {
        "up" => Some(current.saturating_sub(1)),
        "down" => Some((current + 1).min(last)),
        "home" => Some(0),
        "end" => Some(last),
        _ => None,
    }
}

/// @brief 같은 초점으로 행을 순회해도 새 위치가 본문 밖에 가려지지 않게 한다.
fn move_cursor(
    workspace: &mut Workspace, source: &Binding, event: &KeyDownEvent,
    window: &mut Window, cx: &mut Context<Workspace>,
)
{
    let key = &event.keystroke;
    if key.modifiers.control || key.modifiers.alt || key.modifiers.platform
    {
        return;
    }
    let scroll = workspace.scroll.clone();
    let handled = workspace.edit_output(|view, _|
    {
        if view.mode != Mode::Step || Binding::from_record(&view.detail).as_ref() != Some(source)
        {
            return None;
        }
        let table = &mut view.step.table;
        if !table.focus.handle().is_focused(window)
        {
            return None;
        }
        let ids = identities(rows(&validation(&view.detail)["bodies"]))?;
        let next = destination(&key.key, table.cursor(source, &ids), ids.len())?;
        table.cursor = Some((source.clone(), ids[next]));
        table.focus.reveal_after_layout(&scroll);
        Some(())
    });
    if handled.flatten().is_some()
    {
        cx.stop_propagation();
        cx.notify();
    }
}
