//! @brief 표본과 고정 마커를 같은 채널로 표시하고 조회 후 달라진 입력은 다시 확인한다.

use super::{NetworkView, Workspace, alert, complex_text, impedance, metric_text, sample_state, status};
use crate::result_view::{table_with_spans, workbench::command};
use crate::workspace::{control, named_control};
use gpui::{AccessibleAction, Context, Div, Stateful, div, prelude::*, px};
use serde_json::Value;
use std::rc::Rc;

/// @brief 확정한 입력이 마지막 조회와 같은 경우에만 정확한 표본 또는 미기록 안내를 표시한다.
pub(super) fn current_query(query: Option<&str>, committed: Option<&str>) -> bool
{
    query.is_some() && query == committed.map(str::trim)
}

/// @brief 같은 채널에서 주파수를 다시 찾아도 앞선 조회에서 보낸 고정은 적용하지 않는다.
pub(super) fn can_pin(request: uuid::Uuid, current: uuid::Uuid, query: Option<&str>, input: &str) -> bool
{
    request == current && current_query(query, Some(input))
}

#[derive(Clone, Copy)]
enum MarkerAction
{
    Find,
    Pin,
}

impl NetworkView
{
    /// @brief 다른 채널에서 고정한 표본은 표시하지 않고 선택한 주파수의 기준값을 표시한다.
    pub(super) fn marker_panel(
        &self, sample: &Value, descriptor: &Value, mode: usize, cx: &mut Context<Workspace>,
    ) -> Stateful<Div>
    {
        let input = self.input.read(cx);
        let current = current_query(self.query.as_deref(), input.committed_value());
        let remove_focus = input.focus.clone();
        let exact = &self.exact["point"];
        let fixed = self.fixed.get(&self.channel);
        let can_fix = current && exact["frequency_hz"].as_f64().is_some_and(|frequency|
        {
            fixed.is_none_or(|points| !points.contains_key(&frequency.to_bits()))
        });
        let mut markers = vec![("network-marker".to_owned(), "선택 표본", sample)];
        if can_fix
        {
            markers.push(("network-exact-marker".to_owned(), "정확한 주파수", exact));
        }
        markers.extend(fixed.into_iter().flatten().map(|(bits, point)|
            (format!("network-fixed-marker-{bits}"), "고정 마커", point)));
        let rows = markers.into_iter().map(|(id, title, sample)|
        {
            let frequency = sample["frequency_hz"].as_f64().unwrap_or_default() / 1e9;
            let magnitude = metric_text(sample, mode, descriptor);
            let complex = complex_text(&sample["real"], &sample["imag"]);
            let [row, column] = self.channel;
            let reference = if row == column
            {
                impedance(&sample["z0_ohm"][row])
            }
            else
            {
                format!("입력 {}\n출력 {}", impedance(&sample["z0_ohm"][column]), impedance(&sample["z0_ohm"][row]))
            };
            (id, vec![title.to_owned(), format!("{frequency:.9} GHz"), magnitude, complex,
                reference, sample_state(&sample["status"]).to_owned()])
        }).collect();
        let mut controls = div().flex().flex_wrap().items_center().gap_2()
            .child(div().w(px(228.)).child(self.input.clone()))
            .child(self.marker_button(MarkerAction::Find, cx).track_focus(&self.marker_focus[1].focus));
        if can_fix
        {
            controls = controls.child(div().id(format!("network-pin-{}", self.lookup))
                .child(self.marker_button(MarkerAction::Pin, cx).track_focus(&self.marker_focus[2].focus)));
        }
        let mut removals = Vec::new();
        for (&bits, _) in fixed.into_iter().flatten()
        {
            let focus = remove_focus.clone();
            let frequency = f64::from_bits(bits);
            let button = named_control(format!("network-fixed-remove-{bits}"), format!("{frequency} Hz 고정 해제"), 77);
            removals.push(command(button, cx, move |view, _|
            {
                if let Some(points) = view.network.fixed.get_mut(&view.network.channel)
                {
                    points.remove(&bits);
                    view.network.marker_focus[0].request();
                }
                Some(focus.clone())
            }));
        }
        // 좁은 본문에서도 고정 해제 두 개를 주파수 입력 옆에 둔다.
        if !can_fix && !removals.is_empty() && removals.len() <= 2
        {
            controls = controls.child(div().flex().flex_col().gap_1().children(removals.drain(..)));
        }
        let controls = div().flex().flex_col().gap_2().child(controls)
            .when(current && self.exact["found"] == false, |panel|
            {
                panel.child(status("network-exact-missing", "입력한 주파수의 기록 표본이 없습니다.".to_owned()))
            })
            .when_some(self.marker_error.as_ref().filter(|_| current), |panel, error|
            {
                panel.child(alert("network-marker-error", error))
            });
        let panel = div().flex().flex_col().gap_2()
            .child(table_with_spans("network-marker-table", "고정 회로망 표본",
                &["마커", "주파수", "표시 값", "복소값", "기준 Z0", "상태"], &[3, 4, 4, 5, 3, 2], rows))
            .child(div().id("network-marker-actions").child(controls));
        let panel = self.marker_focus.iter().fold(panel, |group, target| target.track_from_end(&self.viewport, group));
        div().id("network-marker-area").flex().flex_col().gap_2().child(panel)
            .when(!removals.is_empty(), |area| area.child(div().flex().flex_wrap().gap_2().children(removals)))
    }

    /// @brief 그린 뒤 도착한 접근성 호출에서도 현재 입력과 마지막 조회를 다시 대조한다.
    fn marker_button(&self, action: MarkerAction, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let input = self.input.clone();
        let lookup = self.lookup;
        let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
        {
            let note = input.read(cx);
            let focus = note.focus.clone();
            let Some(value) = note.committed_value().map(|text| text.trim().to_owned()) else
            {
                return;
            };
            let applied = workspace.update_results(|view, project|
            {
                match action
                {
                    MarkerAction::Find => view.network.find_exact(project, &view.detail, &value),
                    MarkerAction::Pin =>
                    {
                        if !can_pin(lookup, view.network.lookup, view.network.query.as_deref(), &value)
                        {
                            return false;
                        }
                        view.network.fix_exact();
                        view.network.marker_focus[0].request();
                    }
                }
                true
            });
            if applied == Some(true) && matches!(action, MarkerAction::Pin)
            {
                focus.focus(window, cx);
            }
            cx.notify();
        }));
        let button = match action
        {
            MarkerAction::Find => control("network-exact-find", "정확한 표본 찾기", 75),
            MarkerAction::Pin => control("network-fixed-add", "고정 마커 추가", 76),
        };
        let click = activate.clone();
        button.on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
    }
}
