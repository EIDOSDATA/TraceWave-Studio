//! @brief 최대 차이 원문을 닫지 않고 인접한 수준 쌍이나 표에서 고른 쌍을 연다.

use super::{LEVELS, StudyView, Visit, Workspace, array, levels};
use crate::result_view::status;
use crate::workspace::named_control;
use gpui::{Context, Div, KeyDownEvent, Stateful, prelude::*, rgb};
use serde_json::Value;

/// @brief 중간 행이 미완료이거나 두 비교가 같은 수준을 공유하지 않으면 건너뛰지 않는다.
pub(super) fn neighbors(report: &Value, index: usize) -> [Option<usize>; 2]
{
    let rows = array(&report["assessment"]["comparisons"]);
    let target = |candidate: usize| -> Option<usize>
    {
        if index >= LEVELS - 1 || candidate >= LEVELS - 1
        {
            return None;
        }
        let first = rows.get(index.min(candidate))?;
        let last = rows.get(index.max(candidate))?;
        levels(report, first)?;
        levels(report, last)?;
        (first["right"] == last["left"]).then_some(candidate)
    };
    [index.checked_sub(1).and_then(target), index.checked_add(1).and_then(target)]
}

impl StudyView
{
    /// @brief 제목에 초점이 있을 때만 좌우 키를 받아 표본과 판정, 실행 지문을 함께 바꾼다.
    pub(super) fn peak_heading(&self, heading: Stateful<Div>, neighbors: &[Option<usize>; 2],
        cx: &mut Context<Workspace>) -> Div
    {
        let [previous, next] = *neighbors;
        let guide = match (previous, next)
        {
            (Some(_), Some(_)) => "← → 수준 쌍 이동",
            (Some(_), None) => "← 이전 쌍",
            (None, Some(_)) => "→ 다음 쌍",
            (None, None) => return self.peak.heading.track_section(heading),
        };
        let heading = heading.flex().flex_wrap().justify_between().items_center().gap_x_2().pr_2()
            .aria_description(guide)
            .child(status("study-peak-guide", guide.to_owned()).text_xs().text_color(rgb(0x465a70)));
        let visit = Visit::new(self);
        let handle = self.peak.heading.handle();
        let heading = heading.on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, window, cx|
        {
            if !handle.is_focused(window) || event.keystroke.modifiers.modified()
            {
                return;
            }
            let index = match event.keystroke.key.as_str()
            {
                "left" => previous,
                "right" => next,
                _ => None,
            };
            if let Some(index) = index && visit.open(workspace, index, window, cx)
            {
                cx.stop_propagation();
            }
        }));
        self.peak.heading.track_section(heading)
    }

    /// @brief 이동할 수 있는 쪽에만 단추를 두고 화면과 접근성 이름에 도착할 수준을 표시한다.
    pub(super) fn peak_navigation(&self, mut actions: Div, neighbors: [Option<usize>; 2],
        cx: &mut Context<Workspace>) -> Div
    {
        let pairs = array(&self.report["assessment"]["comparisons"]);
        let choices = [("study-peak-prev", "이전 쌍"), ("study-peak-next", "다음 쌍")];
        for (slot, ((id, direction), target)) in choices.into_iter().zip(neighbors).enumerate()
        {
            if let Some(index) = target && let Some(label) = levels(&self.report, &pairs[index])
            {
                let title = if slot == 0
                {
                    format!("← {label}")
                }
                else
                {
                    format!("{label} →")
                };
                let button = named_control(id, title, 68 + slot as isize)
                    .aria_label(format!("{direction} · {label}"));
                let button = Visit::new(self).button(button, index, cx);
                actions = actions.child(self.peak.adjacent[slot].track(button));
            }
        }
        actions
    }

    /// @brief 저장된 판정표에서 고른 행을 강조하고 선택할 수 있는 칸에만 포인터 동작을 연결한다.
    pub(in crate::result_view::study) fn peak_cell(&self, cell: Stateful<Div>, index: usize,
        cx: &Context<Workspace>) -> Stateful<Div>
    {
        if self.peak.index() == Some(index)
        {
            return cell.bg(rgb(0xdbeafb)).text_color(rgb(0x153f6e)).aria_selected(true);
        }
        let pairs = array(&self.report["assessment"]["comparisons"]);
        if index >= self.peak.buttons.len() || pairs.get(index).and_then(|row| levels(&self.report, row)).is_none()
        {
            return cell;
        }
        let visit = Visit::new(self);
        cell.cursor_pointer().hover(|style| style.bg(rgb(0xeaf1fb)))
            .on_click(cx.listener(move |workspace, _, window, cx|
            {
                visit.open(workspace, index, window, cx);
            }))
    }
}
