//! @brief 검사 개정에서 선택한 매개변수에 연결된 도체를 2D 설계에서 찾는다.

use super::{Workspace, control, label, rows, section_title, text, uuid};
use super::parameter_check::Selection;
use crate::workspace::named_control;
use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*};
use serde_json::Value;
use uuid::Uuid;

const PAGE: usize = 8;

pub(super) struct RelatedConductors
{
    offset: usize,
    error: Option<String>,
    previous: FocusHandle,
    next: FocusHandle,
}

impl RelatedConductors
{
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self { offset: 0, error: None, previous: cx.focus_handle().tab_index(145).tab_stop(true),
            next: cx.focus_handle().tab_index(146).tab_stop(true) }
    }

    pub(super) fn reset(&mut self)
    {
        self.offset = 0;
        self.error = None;
    }

    /// @brief 검사 개정과 목표·매개변수 식별자를 도체 위치 요청에 함께 보관한다.
    pub(super) fn render(&self, conductors: &Value, selection: Selection, cx: &mut Context<Workspace>) -> Div
    {
        let conductors = rows(conductors);
        let panel = div().flex().flex_col().gap_2().child(section_title("관련 도체"));
        if conductors.is_empty()
        {
            return panel.child(label("target-parameter-conductors-empty",
                "이 매개변수를 참조하는 도체가 저장 개정에 없습니다.".to_owned()));
        }

        let end = (self.offset + PAGE).min(conductors.len());
        panel.child(label("target-parameter-conductors-count", format!("도체 {}~{end}번 · 총 {}개", self.offset + 1, conductors.len())))
            .child(div().flex().flex_wrap().gap_2()
                .when(self.offset > 0, |panel| panel.child(control("target-parameter-conductors-previous", "이전 도체", 145)
                    .track_focus(&self.previous)
                    .on_click(cx.listener(|view, _, window, cx| view.page_target_parameter_conductors(true, window, cx)))))
                .when(end < conductors.len(), |panel| panel.child(control("target-parameter-conductors-next", "다음 도체", 146)
                    .track_focus(&self.next)
                    .on_click(cx.listener(|view, _, window, cx| view.page_target_parameter_conductors(false, window, cx))))))
            .child(div().id("target-parameter-conductors").accessibility_id("target-parameter-conductors")
                .role(Role::Group).aria_label("저장 매개변수와 관련된 도체").flex().flex_wrap().gap_2()
                .children(conductors[self.offset..end].iter().enumerate().filter_map(|(index, conductor)| {
                    let id = uuid(&conductor["id"])?;
                    let name = conductor["name"].as_str().filter(|name| !name.is_empty());
                    let label = name.unwrap_or_else(|| kind(&conductor["kind"]));
                    let title = name.map_or_else(|| format!("{label} {id}"), str::to_owned);
                    Some(named_control(format!("target-parameter-conductor-{id}"), title, 150 + index as isize)
                        .aria_label(format!("{label} · 2D 설계에서 찾기 · {id}"))
                        .on_click(cx.listener(move |view, _, window, cx|
                        {
                            if view.accepts_parameter_action(selection)
                            {
                                view.locate_target_parameter_conductor(selection.revision, id, window, cx);
                            }
                        })))
                })))
            .when_some(self.error.as_ref(), |panel, error| panel.child(div().id("target-parameter-conductor-error")
                .role(Role::Alert).aria_label(error.clone()).child(error.clone())))
    }

    pub(super) fn page(&mut self, count: usize, backwards: bool, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.error = None;
        if backwards
        {
            self.offset = self.offset.saturating_sub(PAGE);
        }
        else if self.offset + PAGE < count
        {
            self.offset += PAGE;
        }

        if self.offset == 0
        {
            self.next.focus(window, cx);
        }
        else if self.offset + PAGE >= count
        {
            self.previous.focus(window, cx);
        }
    }
}

impl Workspace
{
    fn locate_target_parameter_conductor(&mut self, revision: Uuid, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let error = self.locate_checked_conductor(revision, id, window, cx);
        if let Some(conductors) = self.target_band.as_mut().and_then(|band| band.constraints.as_mut())
            .and_then(|rules| rules.parameters.as_mut()).map(|parameter| &mut parameter.conductors)
        {
            if error.is_some()
            {
                self.scroll.scroll_to_bottom();
            }
            conductors.error = error;
            cx.notify();
        }
    }
}

fn kind(value: &Value) -> &'static str
{
    match text(value)
    {
        "line_path" => "선",
        "arc_path" => "원호",
        "planar_region" => "영역",
        "pad" => "패드",
        "via" => "비아",
        _ => "도체",
    }
}
