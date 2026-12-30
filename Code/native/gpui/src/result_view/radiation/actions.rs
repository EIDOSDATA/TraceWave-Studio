//! @brief 선택 표본 복사와 표의 키보드 이동을 실제 확인한 원문의 좌표에 한정한다.

use super::{RadiationView, Tab, Workspace, array, control, selection};
use gpui::{ClipboardItem, Context, Div, KeyDownEvent, Role, Window, div, prelude::*};

/// @brief 표에서 직접 선택한 한 표본의 원래 복소 성분과 편파 규약을 함께 복사한다.
fn copy(workspace: &mut Workspace, cx: &mut Context<Workspace>)
{
    let text = workspace.update_results(|view, _|
    {
        if !view.radiation.current(view)
        {
            return None;
        }
        let table = &mut view.radiation;
        let sample = selection::sample(&table.page, view.frequency, table.selected_phi);
        table.copied = true;
        Some(sample.to_string())
    }).flatten();
    if let Some(text) = text
    {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }
    cx.notify();
}

/// @brief 표에 초점을 두었을 때만 Ctrl+C와 방향키를 처리하고 편집기와 공용 단축키를 가로채지 않는다.
pub(super) fn key_down(workspace: &mut Workspace, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let modifiers = &event.keystroke.modifiers;
    let key = event.keystroke.key.as_str();
    if modifiers.alt || modifiers.shift || modifiers.platform
    {
        return;
    }
    let focused = workspace.update_results(|view, _|
    {
        view.radiation.current(view) && view.radiation.table_focus.handle().is_focused(window)
    }).unwrap_or(false);
    if !focused
    {
        return;
    }
    if modifiers.control
    {
        if key == "c"
        {
            cx.stop_propagation();
            copy(workspace, cx);
        }
        return;
    }
    let scroll = workspace.scroll.clone();
    let moved = workspace.update_results(|view, project|
    {
        let table = &view.radiation;
        let count = table.page["theta_count"].as_u64()? as usize;
        let columns = array(&table.page["phi_deg"]).len();
        let current = table.direction();
        let [theta, phi] = selection::shifted(current, [count, columns], key)?;
        if [theta, phi] != current
        {
            view.radiation.select_direction(theta, phi);
            view.radiation.table_focus.reveal_after_layout(&scroll);
            if theta != current[0]
            {
                view.load_radiation(project);
            }
        }
        Some(())
    }).flatten();
    if moved.is_some()
    {
        cx.stop_propagation();
        cx.notify();
    }
}

impl RadiationView
{
    /// @brief 표본 하나의 복사와 현재 θ의 전체 φ 내보내기를 구분한다.
    pub(super) fn actions(&self, cx: &mut Context<Workspace>) -> Div
    {
        let show = if self.show_conditions
        {
            "원본 조건 닫기"
        }
        else
        {
            "원본 조건 보기"
        };
        let sample = control("radiation-copy-sample", "선택 표본 복사", 47)
            .aria_description("표에 초점을 두고 Ctrl+C");
        div().flex().flex_wrap().gap_2().items_center()
            .child(self.copy_focus.track(self.visit.invoke(sample, cx, |workspace, _, cx| copy(workspace, cx))))
            .child(self.conditions_focus.track(self.visit.command(control("radiation-show-conditions", show, 48)
                .aria_expanded(self.show_conditions), cx, |view, _|
            {
                view.radiation.show_conditions = !view.radiation.show_conditions;
                view.radiation.visit = super::visit::Visit::new();
                Some(view.radiation.conditions_focus.handle())
            })))
            .child(self.return_cut.track(self.visit.command(control("radiation-return-cut", "선택 방향의 2D 절단면", 49), cx, |view, project|
            {
                view.tab = Tab::Pattern;
                view.pattern.show_surface = false;
                view.load_view(project);
                view.pattern.focus_handle(view)
            })))
            .when(self.copied, |row| row.child(div().id("radiation-copy-status").accessibility_id("radiation-copy-status")
                .role(Role::Status).aria_label("선택 표본을 복사했습니다.").child("선택 표본을 복사했습니다.")))
    }
}
