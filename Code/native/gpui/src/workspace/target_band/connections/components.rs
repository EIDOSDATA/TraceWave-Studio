//! @brief 저장 검사에서 확인된 도체와 실제 연결 성분을 2D 설계에 연결한다.

use super::{Workspace, evidence::Selection, label, rows, section_title, uuid};
use crate::workspace::{FocusTarget, named_control};
use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*};
use serde_json::Value;
use uuid::Uuid;

const PAGE: usize = 8;

pub(super) struct Components
{
    offsets: [usize; 2],
    error: Option<String>,
    endpoints: [FocusTarget; 2],
    previous: [FocusHandle; 2],
    next: [FocusHandle; 2],
}

impl Components
{
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self { offsets: [0; 2], error: None,
            endpoints: std::array::from_fn(|side| FocusTarget::new(90 + side as isize, window, cx)),
            previous: std::array::from_fn(|side| cx.focus_handle().tab_index(92 + 10 * side as isize).tab_stop(true)),
            next: std::array::from_fn(|side| cx.focus_handle().tab_index(93 + 10 * side as isize).tab_stop(true)) }
    }

    pub(super) fn reset(&mut self)
    {
        self.offsets = [0; 2];
        self.error = None;
    }

    /// @brief 양단과 같은 성분에 있는 도체만 검사 당시의 선택에 연결한다.
    pub(super) fn render(&self, record: &Value, report: &Value, selection: Selection, cx: &mut Context<Workspace>) -> Div
    {
        let endpoints = [&record["endpoints"][0]["id"], &record["endpoints"][1]["id"]];
        let components = rows(&report["connectivity"]["components"]);
        let groups = endpoints.map(|id| component_for(id, components));
        let same = groups[0].is_some() && groups[0] == groups[1];
        let panel = div().flex().flex_col().gap_2().child(div().flex().flex_wrap().gap_2()
            .children(endpoints.into_iter().enumerate().filter_map(|(side, value)|
            {
                let id = uuid(value)?;
                let title = if side == 0 { "대상 A 위치" } else { "대상 B 위치" };
                let locate = named_control(format!("connection-locate-endpoint-{side}"), title, 90 + side as isize)
                    .aria_label(format!("{title} · 2D 설계에서 찾기 · {id}"))
                    .on_click(cx.listener(move |view, _, window, cx| view.locate_connection_conductor(selection, id, window, cx)));
                Some(self.endpoints[side].track(locate))
            })));

        panel.children(groups.into_iter().enumerate().filter_map(|(side, group)|
        {
            let group = group?;
            if same && side == 1
            {
                return None;
            }
            let head = if same
            {
                "대상 A와 B의 연결 성분"
            }
            else if side == 0
            {
                "대상 A의 연결 성분"
            }
            else
            {
                "대상 B의 연결 성분"
            };
            Some(self.render_group(side, head, rows(group), &report["conductor_labels"], selection, cx))
        }))
            .when_some(self.error.as_ref(), |panel, error| panel.child(div().id("connection-component-error")
                .accessibility_id("connection-component-error").role(Role::Alert).aria_label(error.clone()).child(error.clone())))
    }

    /// @brief 성분을 바꾼 뒤에는 기존 검사 쪽의 항목을 선택하지 않는다.
    fn render_group(&self, side: usize, title: &str, group: &[Value], names: &Value, selection: Selection, cx: &mut Context<Workspace>) -> Div
    {
        let first = self.offsets[side];
        let end = (first + PAGE).min(group.len());
        let count = group.len();
        let base = 92 + 10 * side as isize;
        div().child(div().id(format!("connection-component-{side}")).accessibility_id(format!("connection-component-{side}"))
            .role(Role::Group).aria_label(title.to_owned()).flex().flex_col().gap_2()
            .child(section_title(title.to_owned()))
            .child(label(format!("connection-component-{side}-count"), format!("도체 {}~{end}번 · 총 {count}개", first + 1)))
            .child(div().flex().flex_wrap().gap_2()
                .when(first > 0, |panel| panel.child(named_control(format!("connection-component-{side}-previous"), "이전 성분 도체", base)
                    .track_focus(&self.previous[side])
                    .on_click(cx.listener(move |view, _, window, cx| view.page_connection_component(selection, side, count, true, window, cx)))))
                .when(end < count, |panel| panel.child(named_control(format!("connection-component-{side}-next"), "다음 성분 도체", base + 1)
                    .track_focus(&self.next[side])
                    .on_click(cx.listener(move |view, _, window, cx| view.page_connection_component(selection, side, count, false, window, cx))))))
            .child(div().flex().flex_wrap().gap_2().children(group[first..end].iter().enumerate().filter_map(|(index, value)|
            {
                let id = uuid(value)?;
                let key = value.as_str()?;
                let name = names[key].as_str().unwrap_or(key);
                Some(named_control(format!("connection-component-{side}-conductor-{id}"), name.to_owned(), base + 2 + index as isize)
                    .aria_label(format!("{name} · 성분 도체 2D 위치 · {id}"))
                    .on_click(cx.listener(move |view, _, window, cx| view.locate_connection_conductor(selection, id, window, cx))))
            }))))
    }
}

fn component_for<'a>(conductor: &Value, groups: &'a [Value]) -> Option<&'a Value>
{
    if conductor.is_null()
    {
        return None;
    }
    groups.iter().find(|group| rows(group).contains(conductor))
}

impl Workspace
{
    /// @brief 현재 설계와 검사 화면이 같은 저장 개정일 때만 도체 이동 요청을 받는다.
    fn connection_selection(&self) -> Option<Selection>
    {
        let view = self.target_band.as_ref()?.connections.as_ref()?;
        let selected = view.selected?;
        let clean = !view.editing() && self.project.head() == self.project.saved_revision();
        let report = view.verification.current(&view.report["revision_id"], clean)?;
        let record = rows(&view.report["records"]).iter().find(|row| uuid(&row["id"]) == Some(selected))?;
        Selection::read(report, record).filter(|key| key.revision == self.project.head())
    }

    /// @brief 지연된 선택이 다른 범위의 형상을 가리키지 않도록 검사한다.
    fn locate_connection_conductor(&mut self, selection: Selection, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.connection_selection() != Some(selection)
        {
            return;
        }
        let error = self.locate_checked_conductor(selection.revision, id, window, cx);
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
        {
            if error.is_some()
            {
                self.scroll.scroll_to_bottom();
            }
            view.components.error = error;
            cx.notify();
        }
    }

    /// @brief 이전 범위에서 요청한 쪽 이동이 현재 목록의 범위를 초과하지 않도록 한다.
    fn page_connection_component(&mut self, selection: Selection, side: usize, count: usize, backwards: bool,
        window: &mut Window, cx: &mut Context<Self>)
    {
        if self.connection_selection() != Some(selection)
        {
            return;
        }
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
        {
            let sections = &mut view.components;
            let offset = &mut sections.offsets[side];
            if backwards
            {
                *offset = offset.saturating_sub(PAGE);
            }
            else if *offset + PAGE < count
            {
                *offset += PAGE;
            }

            if *offset == 0
            {
                sections.next[side].focus(window, cx);
            }
            else if *offset + PAGE >= count
            {
                sections.previous[side].focus(window, cx);
            }
            sections.error = None;
            cx.notify();
        }
    }
}
