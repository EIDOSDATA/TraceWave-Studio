//! @brief 사용자가 선택한 한 결과에서만 각 주파수의 기준 임피던스를 탐색한다.

use super::{SourcesView, Value, Workspace, band, control, reference, samples, uuid};
use crate::result_view::PortResultReference;
use gpui::{AccessibleAction, Context, Div, KeyDownEvent, Role, Stateful, Window, div, prelude::*, rgb};
use std::rc::Rc;

/// @brief 포인터·키보드·접근성 실행을 동일한 명령에 연결한다.
pub(super) fn command(
    generation: super::Uuid, button: Stateful<Div>, cx: &mut Context<Workspace>,
    action: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> Stateful<Div>
{
    let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
    {
        if workspace.port_view.as_ref().is_some_and(|view| view.reference_page() && view.sources.generation == generation)
        {
            action(workspace, window, cx);
        }
    }));
    let click = activate.clone();
    button.on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
}

impl SourcesView
{
    /// @brief 결과를 직접 고르기 전에는 표본이 없음을 유지한다.
    pub(super) fn result_controls(&self, port: &Value, table: Stateful<Div>, cx: &mut Context<Workspace>) -> Div
    {
        let open = command(self.generation, control("port-open-result-reference", "결과에서 Z0 보기", 89), cx, |workspace, window, cx|
        {
            if let Some(ports) = &mut workspace.port_view
            {
                ports.sources.generation = super::Uuid::new_v4();
                ports.sources.return_from_results = true;
                ports.sources.show_details = false;
                ports.sources.result = None;
            }
            workspace.open_port_reference_results(window, cx);
        });
        let panel = div().w_full().min_w_0().flex().flex_col().gap_1()
            .child(self.result_button.track_input_section(div().flex()
                .child(open.track_focus(&self.result_button.handle()))));
        let Some(value) = self.result.as_ref().and_then(|reading| reading.verified.as_ref().ok()) else
        {
            return panel.child(table);
        };
        let index = value.position;
        let count = value.count;
        let Some(hz) = value.sample["frequency_hz"].as_f64() else
        {
            return panel.child(table);
        };
        let z0 = samples::impedance(&value.sample["z0_ohm"][value.port_index]);
        let title = format!("선택 표본 {}번 · 총 {count}개 · {hz} Hz · Z0 {z0}", index + 1);
        let position = band::position(port, hz);
        let limits = position.description(port);
        let (background, foreground) = match position
        {
            band::Position::Inside => (0xeaf3ff, 0x174d91),
            band::Position::Above | band::Position::Below => (0xfff1d5, 0x793a00),
            band::Position::Unknown => (0xe9edf3, 0x38475b),
        };
        let field = div().id("port-result-z0-selected").accessibility_id("port-result-z0-selected")
            .role(Role::Group).aria_label(format!("{title} · {limits}"))
            .aria_description("좌우 화살표로 표본 이동 · Home 첫 표본 · End 마지막 표본")
            .border_1().border_color(rgb(0xd5deea)).p_1().bg(rgb(0xf5f8fc))
            .focus(|style| style.border_color(rgb(0x1464ce))).on_key_down(cx.listener(sample_key))
            .flex().flex_wrap().items_center().justify_between().gap_1()
            .child(div().min_w_0().child(title))
            .child(div().min_w_0().text_xs().px_1().py_1().bg(rgb(background)).text_color(rgb(foreground)).child(limits));
        let comparison = div().w_full().min_w_0().flex().flex_col().gap_1().child(table);
        let sample = div().min_w_0().flex().flex_col().gap_1().child(field.track_focus(&self.sample.handle()));
        if count <= 1
        {
            return panel.child(self.sample.track_trailing_preview(comparison.child(sample)));
        }
        let mut buttons = div().flex().flex_wrap().items_center().gap_1();
        for (slot, (id, title, key)) in [
            ("port-result-z0-first", "첫 표본", "home"),
            ("port-result-z0-prev", "이전 표본", "left"),
            ("port-result-z0-next", "다음 표본", "right"),
            ("port-result-z0-last", "마지막 표본", "end"),
        ].into_iter().enumerate()
        {
            if samples::position(index, count, key) == Some(index)
            {
                continue;
            }
            let button = command(self.generation, control(id, title, 91 + slot as isize), cx, move |view, window, cx|
                move_sample(view, key, window, cx));
            buttons = buttons.child(self.moves[slot].track(button));
        }
        let sample = sample.child(buttons.child(div().text_xs().child("← → 표본 이동 · Home 처음 · End 끝")));
        // 저항과 기준면을 표본에 붙인다. 긴 출처로 한 화면을 넘는 경우에는 이동할 표본을 우선한다.
        panel.child(self.sample.track_trailing_preview(comparison.child(sample)))
    }
}

/// @brief 표본 영역에 초점이 있을 때만 이동 키를 사용한다.
fn sample_key(view: &mut Workspace, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let modifiers = &event.keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.shift || modifiers.platform
        || !view.port_view.as_ref().is_some_and(|ports| ports.sources.sample.handle().is_focused(window))
    {
        return;
    }
    let key = event.keystroke.key.as_str();
    if matches!(key, "left" | "right" | "home" | "end")
    {
        cx.stop_propagation();
        move_sample(view, key, window, cx);
    }
}

/// @brief 이미 다른 급전이나 개정으로 전환한 경우에는 이전 명령이 선택한 표본을 덮어쓰지 않는다.
fn move_sample(workspace: &mut Workspace, key: &str, window: &mut Window, cx: &mut Context<Workspace>)
{
    let Some(ports) = &mut workspace.port_view else
    {
        return;
    };
    let revision = &ports.report["revision_id"];
    let (Some(port), Some(saved)) = (ports.selected, uuid(revision)) else
    {
        return;
    };
    let PortResultReference::Matching { result, .. } = reference(workspace.results.as_deref(), Some(port), revision) else
    {
        return;
    };
    let Some(reading) = &mut ports.sources.result else
    {
        return;
    };
    if !reading.matches(&workspace.project, port, saved, result)
    {
        return;
    }
    let Ok(selected) = &reading.verified else
    {
        return;
    };
    if let Some(position) = samples::position(selected.position, selected.count, key)
    {
        reading.move_to(&workspace.project, position);
        ports.sources.generation = super::Uuid::new_v4();
        if reading.verified.is_ok()
        {
            ports.sources.sample.focus_after_layout(&workspace.scroll, window, cx);
        }
        else
        {
            ports.sources.result_button.focus(window, cx);
        }
        cx.notify();
    }
}
