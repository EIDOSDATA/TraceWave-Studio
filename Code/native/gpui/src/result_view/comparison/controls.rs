//! @brief 고정 원본과 포트 대응을 변경하고 조회와 페이지 전환 뒤의 초점을 관리한다.

use super::{ComparisonView, Workspace, array, paging::Request};
use crate::result_view::{ResultView, Tab, measurement::comparison_report, status, workbench::command};
use crate::workspace::{control, named_control};
use gpui::{Context, Div, FocusHandle, Stateful, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::Project;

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
    /// @brief 페이지나 포트 구성이 바뀐 뒤 도착한 이전 화면의 입력을 무시한다.
    pub(super) fn page_command(
        &self, button: Stateful<Div>, cx: &mut Context<Workspace>,
        handler: impl Fn(&mut ResultView, &Project) -> Option<FocusHandle> + 'static,
    ) -> Stateful<Div>
    {
        let generation = self.pages.generation;
        command(button, cx, move |view, project|
        {
            if view.tab != Tab::Compare || generation != view.comparison.pages.generation || view.comparison.has_draft()
            {
                return None;
            }
            handler(view, project)
        })
    }

    /// @brief 표시 가능한 곡선이 없는 경우에는 범위나 오류로 초점을 보낸다.
    pub(super) fn output_handle(&self) -> FocusHandle
    {
        if self.pages.failure.is_some()
        {
            return self.retry.handle();
        }
        self.sample_handle()
    }

    /// @brief A와 B를 실제로 지정한 시점에만 비교 슬롯을 바꾼다.
    pub(super) fn slots(&self, pending: &Value, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let choices = [("comparison-select-a", "기준 A로 선택"), ("comparison-select-b", "비교 B로 선택")];
        // 예비 선택을 바꿔도 고정한 비교표와 별도 곡선의 상태는 유지한다.
        let generation = self.pending_generation;
        let mut row = div().id(format!("comparison-pending-{generation}")).flex().flex_wrap().gap_1();
        for (index, (id, title)) in choices.into_iter().enumerate()
        {
            let source = pending["source"].clone();
            let pin = pending["pin"].clone();
            let button = control(id, title, 42 + index as isize);
            row = row.child(self.slot_focus[index].track(self.page_command(button, cx, move |view, _|
            {
                if view.comparison.pending_generation != generation
                    || view.detail["source"] != source || view.detail["pin"] != pin
                {
                    return None;
                }
                view.comparison.capture(index, view.detail.clone());
                Some(view.comparison.slot_focus[index].handle())
            })));
        }
        row.child(self.add_curve(pending, cx))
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
                let button = self.page_command(button, cx, move |view, _|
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
                row = row.child(self.channel_focus[axis].track(self.page_command(button, cx, move |view, _|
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
                .when(self.pages.page.is_object() && self.pages.conditions == conditions, |button|
                {
                    button.bg(rgb(0xe5eefc)).border_color(rgb(0x1464ce)).aria_label(format!("{title} · 선택됨"))
                });
            row = row.child(self.mode_focus[index].track(self.page_command(button, cx, move |view, project|
            {
                Some(view.comparison.read(project, conditions, Request::FIRST))
            })));
        }
        row.children(self.installation_button(cx)).when(self.has_record() && self.pages.failure.is_none(), |row|
        {
            row.child(comparison_report::prepare_button(&self.report, self.pages.generation, cx))
        })
    }
}
