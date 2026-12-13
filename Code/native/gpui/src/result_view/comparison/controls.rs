//! @brief 고정 원본과 포트 대응을 변경하고 조회와 페이지 전환 뒤의 초점을 관리한다.

use super::{ComparisonView, PAGE_SIZE, Workspace, array};
use crate::result_view::{measurement::comparison_report, status, workbench::command};
use crate::workspace::{control, named_control};
use gpui::{Context, Div, FocusHandle, div, prelude::*, rgb};
use serde_json::Value;

/// @brief 양쪽의 포트 식별자가 모두 고유할 때만 자동 대응하고 나머지는 표시 순서를 사용한다.
pub(super) fn port_order(left: &[Value], right: &[Value]) -> Vec<usize>
{
    if left.len() != right.len()
    {
        return Vec::new();
    }
    let mut order = Vec::with_capacity(left.len());
    for id in left
    {
        if let Some(index) = right.iter().position(|candidate| candidate == id)
            && !id.is_null() && !order.contains(&index)
        {
            order.push(index);
        }
        else
        {
            return (0..left.len()).collect();
        }
    }
    order
}

/// @brief 두 자릿수 포트 번호의 입력과 출력을 구분한다.
pub(super) fn channel_name(kind: &str, [row, column]: [usize; 2]) -> String
{
    if row >= 9 || column >= 9
    {
        return format!("{kind}({}, {})", row + 1, column + 1);
    }
    format!("{kind}{}{}", row + 1, column + 1)
}

fn port_name(descriptor: &Value, index: usize) -> String
{
    format!("{} {}", index + 1, descriptor["port_names"][index].as_str().unwrap_or("포트"))
}

/// @brief 페이지 경계에서 누른 버튼이 사라지면 반대 방향을 선택한다.
pub(super) fn page_target(page: &Value, direction: usize) -> Option<usize>
{
    let available = [page["offset"].as_u64().is_some_and(|offset| offset > 0), page["next_offset"].is_u64()];
    [direction, 1 - direction].into_iter().find(|index| available[*index])
}

impl ComparisonView
{
    /// @brief 표시 가능한 곡선이 없는 경우에는 범위나 오류로 초점을 보낸다.
    pub(super) fn output_handle(&self) -> FocusHandle
    {
        if self.error.is_some()
        {
            return self.alert.handle();
        }
        if !self.show_conditions && self.trace.iter().any(|point| point.magnitude.iter().any(Option::is_some))
        {
            return self.chart.focus.clone();
        }
        self.range.handle()
    }

    /// @brief A와 B를 실제로 지정한 시점에만 비교 슬롯을 바꾼다.
    pub(super) fn slots(&self, cx: &mut Context<Workspace>) -> Div
    {
        let choices = [("comparison-select-a", "기준 A로 선택"), ("comparison-select-b", "비교 B로 선택")];
        let mut row = div().flex().flex_wrap().gap_1();
        for (index, (id, title)) in choices.into_iter().enumerate()
        {
            let button = control(id, title, 82 + index as isize);
            row = row.child(self.slot_focus[index].track(command(button, cx, move |view, _|
            {
                view.comparison.capture(index, view.detail.clone());
                Some(view.comparison.slot_focus[index].handle())
            })));
        }
        row
    }

    pub(super) fn mapping(&self, cx: &mut Context<Workspace>) -> Div
    {
        let [left, right] = self.original.each_ref().map(|detail| &detail["descriptor"]);
        let ports = array(&left["port_ids"]).len();
        let kind = left["parameter_kind"].as_str().unwrap_or_default();
        let selection = format!("비교 채널 {}", channel_name(kind, self.channel));
        let mut row = div().flex().flex_wrap().items_center().gap_2().child(status("comparison-channel", selection));
        if self.order.len() == 1
        {
            row = row.child(status("comparison-port-0", format!("A {} → B {}", port_name(left, 0), port_name(right, 0))));
        }
        else if self.order.is_empty()
        {
            row = row.child(status("comparison-port-mismatch", "포트 수가 다른 결과입니다. 원본 조건을 확인하십시오.".to_owned()));
        }
        else
        {
            row = row.child(status("comparison-mapping", "포트 대응".to_owned()));
            for (index, &other) in self.order.iter().enumerate()
            {
                let text = format!("A {} → B {}", port_name(left, index), port_name(right, other));
                let button = named_control(format!("comparison-port-{index}"), text, 85 + index as isize);
                let button = command(button, cx, move |view, _|
                {
                    view.comparison.set_mapping(index);
                    view.comparison.ports.get(index).map(|target| target.handle())
                });
                if let Some(target) = self.ports.get(index)
                {
                    row = row.child(target.track(button));
                }
                else
                {
                    row = row.child(button);
                }
            }
        }
        if ports > 1
        {
            let buttons = [("comparison-channel-row", "다음 출력 포트"), ("comparison-channel-column", "다음 입력 포트")];
            for (axis, (id, title)) in buttons.into_iter().enumerate()
            {
                let button = control(id, title, 97 + axis as isize);
                row = row.child(self.channel_focus[axis].track(command(button, cx, move |view, _|
                {
                    let comparison = &mut view.comparison;
                    comparison.channel[axis] = (comparison.channel[axis] + 1) % ports;
                    comparison.clear();
                    Some(comparison.channel_focus[axis].handle())
                })));
            }
        }
        row
    }

    pub(super) fn queries(&self, cx: &mut Context<Workspace>) -> Div
    {
        let modes = [("comparison-run", "복소 차이 보기"), ("comparison-conditions", "조건 비교 보기")];
        let mut row = div().flex().flex_wrap().gap_2();
        for (index, (id, title)) in modes.into_iter().enumerate()
        {
            let conditions = index == 1;
            let button = control(id, title, 99 + index as isize)
                .when(self.page.is_object() && self.show_conditions == conditions, |button|
                {
                    button.bg(rgb(0xe5eefc)).border_color(rgb(0x1464ce)).aria_label(format!("{title} · 선택됨"))
                });
            row = row.child(self.mode_focus[index].track(command(button, cx, move |view, project|
            {
                view.comparison.show_conditions = conditions;
                view.comparison.read(project, 0);
                Some(view.comparison.output_handle())
            })));
        }
        row.when(self.has_record(), |row| row.child(comparison_report::prepare_button(&self.report, cx)))
    }

    pub(super) fn pages(&self, count: usize, cx: &mut Context<Workspace>) -> Div
    {
        let offset = self.page["offset"].as_u64().unwrap_or_default() as usize;
        let total = self.page["total"].as_u64().unwrap_or_default();
        let range = if count == 0
        {
            format!("표시 0건 · 총 {total}건")
        }
        else
        {
            format!("{}~{}번 · 총 {total}건", offset + 1, offset + count)
        };
        let previous = (offset > 0).then(|| offset.saturating_sub(PAGE_SIZE));
        let next = self.page["next_offset"].as_u64().map(|start| start as usize);
        let choices = [("comparison-page-prev", "이전 비교 페이지", previous), ("comparison-page-next", "다음 비교 페이지", next)];
        let label = status("comparison-range", range).border_1().border_color(rgb(0xffffff))
            .focus(|style| style.border_color(rgb(0x1464ce)));
        let mut line = div().id("comparison-page-controls").flex().flex_wrap().items_center().gap_2()
            .child(self.range.track(label));
        for (index, (id, title, destination)) in choices.into_iter().enumerate()
        {
            if let Some(start) = destination
            {
                let button = control(id, title, 104 + index as isize);
                line = line.child(self.page_focus[index].track(command(button, cx, move |view, project|
                {
                    let comparison = &mut view.comparison;
                    comparison.read(project, start);
                    let target = page_target(&comparison.page, index)
                        .map_or_else(|| comparison.output_handle(), |slot| comparison.page_focus[slot].handle());
                    Some(target)
                })));
            }
        }
        div().child(line)
    }
}
