//! @brief 기대 관계를 저장 규칙과 별도인 입력 초안에서 지정한다.

use super::{Workspace, control, label, rows, section_title, text, uuid};
use crate::{note::Note, workspace::{named_control, navigation_control, scroll_focus}};
use gpui::{Context, Div, Entity, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

mod pair;
mod picker;
#[cfg(test)]
mod tests;

use pair::Pair;

const SIDES: [&str; 2] = ["대상 A", "대상 B"];

pub(super) struct Draft
{
    pub(super) command: Uuid,
    pub(super) record: Option<Uuid>,
    choices: Value,
    name: Entity<Note>,
    reason: Entity<Note>,
    query: Entity<Note>,
    kind: String,
    pair: Pair,
    pick: Option<(usize, Uuid)>,
    side_focus: [FocusHandle; 2],
    endpoints: ScrollAnchor,
    _scroll_sides: [Subscription; 2],
    actions: ScrollAnchor,
    _scroll_reason: Subscription,
    _query_change: Subscription,
}

impl Draft
{
    pub(super) fn new(choices: Value, record: &Value, scroll: ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let name = cx.new(|cx| Note::new("connection-draft-name", "연결 이름", cx).with_tab_index(73)
            .with_value(record["name"].as_str().unwrap_or_default().to_owned()));
        let reason = cx.new(|cx| Note::new("connection-draft-reason", "변경 사유", cx).with_tab_index(110));
        let query = cx.new(|cx| Note::new("connection-draft-query", "도체 이름 또는 ID 검색", cx).with_tab_index(73));
        let pair = Pair::new(record, rows(&choices["objects"]));
        let endpoints = ScrollAnchor::for_handle(scroll.clone());
        let side_focus = std::array::from_fn(|side| cx.focus_handle().tab_index(101 + side as isize).tab_stop(true));
        let side_scroll = side_focus.each_ref().map(|focus| scroll_focus(focus, &endpoints, window, cx));
        let actions = ScrollAnchor::for_handle(scroll);
        let reason_scroll = scroll_focus(&reason.read(cx).focus.clone(), &actions, window, cx);
        let query_change = cx.observe(&query, |_, _, cx| cx.notify());
        name.read(cx).focus.clone().focus(window, cx);

        Self { command: Uuid::new_v4(), record: uuid(&record["id"]), choices, name, reason, query,
            kind: record["kind"].as_str().unwrap_or_default().to_owned(),
            pair, pick: None, side_focus, endpoints, _scroll_sides: side_scroll,
            actions, _scroll_reason: reason_scroll, _query_change: query_change }
    }

    pub(super) fn changes(&self, cx: &Context<Workspace>) -> Result<(Value, String)>
    {
        let name = self.name.read(cx).committed_value().ok_or(Error::Conflict("연결 이름의 문자 조합을 완료하십시오."))?;
        let reason = self.reason.read(cx).committed_value().ok_or(Error::Conflict("변경 사유의 문자 조합을 완료하십시오."))?;
        Ok((json!({"name":name,"kind":self.kind,"object_a":self.pair.ids[0],"object_b":self.pair.ids[1]}), reason.to_owned()))
    }

    /// @brief 중복된 도체를 바꾼 쪽으로 초점을 돌려 다음 키 입력으로 다시 고를 수 있게 한다.
    pub(super) fn focus_duplicate(&self, window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        let Some(side) = self.pair.duplicate() else
        {
            return false;
        };
        self.side_focus[side].focus(window, cx);
        true
    }

    /// @brief 두 끝점에 같은 도체가 연결되면 사유 입력 전에도 해당 위치에서 교정 방법을 안내한다.
    fn render_pair(&self, cx: &mut Context<Workspace>) -> Div
    {
        let duplicate = self.pair.duplicate();
        let targets = (0..SIDES.len()).map(|side|
        {
            let (visible, spoken) = self.pair.endpoint(side, &self.choices);
            named_control(format!("connection-draft-side-{side}"), visible, 101 + side as isize)
                .aria_label(spoken).track_focus(&self.side_focus[side])
                .when(duplicate == Some(side), |button| button.bg(rgb(0xffeeee)))
                .on_click(cx.listener(move |view, _, window, cx| view.pick_connection_side(side, window, cx)))
        });
        div().flex().flex_col().gap_1()
            .child(div().id("connection-draft-endpoints").anchor_scroll(Some(self.endpoints.clone()))
                .flex().flex_wrap().gap_2().children(targets))
            .when_some(duplicate, |panel, side|
            {
                let message = format!("대상 A와 B가 같습니다. {}에서 다른 도체를 선택하거나 미정으로 두십시오.", SIDES[side]);
                panel.child(div().id("connection-draft-duplicate").accessibility_id("connection-draft-duplicate")
                    .role(Role::Alert).aria_label(message.clone()).text_sm().text_color(rgb(0x942b1b))
                    .bg(rgb(0xffeeee)).border_l_2().border_color(rgb(0x942b1b)).px_2().py_1().child(message))
            })
    }

    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        if let Some((side, request)) = self.pick
        {
            return div().w_full().child(self.render_picker(side, request, cx));
        }

        let relation = rows(&self.choices["kinds"]).iter().filter(|choice| !text(&choice["value"]).is_empty())
            .enumerate().map(|(index, choice)|
            {
                let value = text(&choice["value"]).to_owned();
                let active = self.kind == value;
                let mut title = text(&choice["label"]).to_owned();
                if active
                {
                    title.push_str(" · 선택됨");
                }
                navigation_control(format!("connection-draft-kind-{value}"), &title, 75 + index as isize, active)
                    .aria_label(title)
                    .on_click(cx.listener(move |view, _, _, cx| view.set_connection_kind(&value, cx)))
            });

        let title = if self.record.is_some() { "기대 연결 편집" } else { "새 기대 연결" };
        div().w_full().flex().flex_col().gap_2().child(section_title(title))
            .child(self.name.clone()).child(section_title("기대 관계"))
            .child(div().id("connection-draft-kind").accessibility_id("connection-draft-kind").role(Role::Group)
                .aria_label("기대 관계").flex().flex_wrap().gap_2().children(relation))
            .child(self.render_pair(cx))
            .child(div().id("connection-draft-actions").anchor_scroll(Some(self.actions.clone())).flex().flex_col().gap_2()
                .child(self.reason.clone())
                .when_some(error, |panel, error| panel.child(div().id("connection-draft-error").accessibility_id("connection-draft-error")
                    .role(Role::Alert).aria_label(error.to_owned()).child(crate::workspace::input_review::input_detail(error).to_owned())))
                .child(div().flex().flex_wrap().gap_2()
                    .child(control("connection-draft-apply", "기대 연결 적용", 111)
                        .on_click(cx.listener(|view, _, window, cx| view.apply_connection_draft(window, cx))))
                    .child(control("connection-draft-cancel", "취소", 112)
                        .on_click(cx.listener(|view, _, window, cx| view.cancel_connection_draft(window, cx))))))
    }

    pub(super) fn set_kind(&mut self, kind: &str)
    {
        self.kind = kind.to_owned();
    }
}
