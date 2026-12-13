//! @brief 기대 관계를 저장 규칙과 별도인 입력 초안에서 지정한다.

use super::{Workspace, control, label, rows, section_title, text, uuid};
use crate::{note::Note, workspace::{named_control, navigation_control, scroll_focus}};
use gpui::{Context, Div, Entity, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*};
use serde_json::{Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

const SIDES: [&str; 2] = ["대상 A", "대상 B"];
const CHOICES_VISIBLE: usize = 12;

pub(super) struct Draft
{
    pub(super) command: Uuid,
    pub(super) record: Option<Uuid>,
    choices: Value,
    name: Entity<Note>,
    reason: Entity<Note>,
    query: Entity<Note>,
    kind: String,
    objects: [String; 2],
    pick: Option<usize>,
    side_focus: [FocusHandle; 2],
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
        let actions = ScrollAnchor::for_handle(scroll);
        let reason_scroll = scroll_focus(&reason.read(cx).focus.clone(), &actions, window, cx);
        let query_change = cx.observe(&query, |_, _, cx| cx.notify());
        name.read(cx).focus.clone().focus(window, cx);

        Self { command: Uuid::new_v4(), record: uuid(&record["id"]), choices, name, reason, query,
            kind: record["kind"].as_str().unwrap_or_default().to_owned(),
            objects: std::array::from_fn(|side| record["endpoints"][side]["id"].as_str().unwrap_or_default().to_owned()),
            pick: None, side_focus: std::array::from_fn(|side| cx.focus_handle().tab_index(101 + side as isize).tab_stop(true)),
            actions, _scroll_reason: reason_scroll, _query_change: query_change }
    }

    pub(super) fn changes(&self, cx: &Context<Workspace>) -> Result<(Value, String)>
    {
        let name = self.name.read(cx).committed_value().ok_or(Error::Conflict("연결 이름의 문자 조합을 완료하십시오."))?;
        let reason = self.reason.read(cx).committed_value().ok_or(Error::Conflict("변경 사유의 문자 조합을 완료하십시오."))?;
        Ok((json!({"name":name,"kind":self.kind,"object_a":self.objects[0],"object_b":self.objects[1]}), reason.to_owned()))
    }

    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        if let Some(side) = self.pick
        {
            return self.render_picker(side, cx);
        }

        let relation = rows(&self.choices["kinds"]).iter().filter(|choice| !text(&choice["value"]).is_empty())
            .enumerate().map(|(index, choice)| {
                let value = text(&choice["value"]).to_owned();
                let active = self.kind == value;
                let title = text(&choice["label"]).to_owned();
                navigation_control(format!("connection-draft-kind-{value}"), &title, 75 + index as isize, active)
                    .on_click(cx.listener(move |view, _, _, cx| view.set_connection_kind(&value, cx)))
            });

        let title = if self.record.is_some() { "기대 연결 편집" } else { "새 기대 연결" };
        div().w_full().flex().flex_col().gap_2().child(section_title(title))
            .child(self.name.clone()).child(section_title("기대 관계"))
            .child(div().id("connection-draft-kind").accessibility_id("connection-draft-kind").role(Role::Group)
                .aria_label("기대 관계").flex().flex_wrap().gap_2().children(relation))
            .child(div().flex().flex_wrap().gap_2().children(SIDES.into_iter().enumerate().map(|(side, title)| {
                let id = &self.objects[side];
                let name = self.object_name(id);
                named_control(format!("connection-draft-side-{side}"), format!("{title} · {name}"), 101 + side as isize)
                    .track_focus(&self.side_focus[side])
                    .on_click(cx.listener(move |view, _, window, cx| view.pick_connection_side(side, window, cx)))
            })))
            .child(div().id("connection-draft-actions").anchor_scroll(Some(self.actions.clone())).flex().flex_col().gap_2()
                .child(self.reason.clone())
                .when_some(error, |panel, error| panel.child(div().id("connection-draft-error").accessibility_id("connection-draft-error")
                    .role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())))
                .child(div().flex().flex_wrap().gap_2()
                    .child(control("connection-draft-apply", "기대 연결 적용", 111)
                        .on_click(cx.listener(|view, _, window, cx| view.apply_connection_draft(window, cx))))
                    .child(control("connection-draft-cancel", "취소", 112)
                        .on_click(cx.listener(|view, _, window, cx| view.cancel_connection_draft(window, cx))))))
    }

    fn object_name<'a>(&'a self, id: &'a str) -> &'a str
    {
        rows(&self.choices["objects"]).iter().find(|choice| choice["value"] == id)
            .map_or(id, |choice| text(&choice["label"]))
    }

    fn render_picker(&self, side: usize, cx: &mut Context<Workspace>) -> Div
    {
        let query = self.query.read(cx).value().trim().to_lowercase();
        let objects = rows(&self.choices["objects"]);
        let matches = objects.iter().filter(|row| !text(&row["value"]).is_empty() &&
            (text(&row["label"]).to_lowercase().contains(&query) || text(&row["value"]).to_lowercase().contains(&query)));
        let count = matches.clone().count();
        let displayed = count.min(CHOICES_VISIBLE);
        div().w_full().flex().flex_col().gap_2().child(section_title(format!("{} 선택", SIDES[side])))
            .child(div().flex().child(control("connection-draft-object-back", "편집으로 돌아가기", 65)
                .on_click(cx.listener(|view, _, window, cx| view.close_connection_picker(window, cx)))))
            .child(self.query.clone())
            .child(div().flex().child(control("connection-draft-object-none", "미정으로 두기", 74)
                .on_click(cx.listener(|view, _, window, cx| view.set_connection_object("", window, cx)))))
            .child(label("connection-draft-objects-count", format!("도체 {displayed}개 표시 · 총 {count}개")))
            .when(count > CHOICES_VISIBLE, |panel| panel.child(label("connection-draft-object-narrow",
                "더 많은 글자나 도체 ID를 입력해 목록을 좁히십시오.".to_owned())))
            .child(div().id("connection-draft-objects").accessibility_id("connection-draft-objects").role(Role::Group)
                .aria_label("선택할 도체").flex().flex_wrap().gap_2().children(matches.take(CHOICES_VISIBLE).enumerate().map(|(index, row)| {
                    let id = text(&row["value"]).to_owned();
                    let name = text(&row["label"]).to_owned();
                    let active = self.objects[side] == id;
                    let mut caption = format!("{name} · {id}");
                    if active
                    {
                        caption.push_str(" · 선택됨");
                    }
                    navigation_control(format!("connection-draft-object-{id}"), &name, 75 + index as isize, active)
                        .aria_label(caption)
                        .on_click(cx.listener(move |view, _, window, cx| view.set_connection_object(&id, window, cx)))
                })))
    }

    pub(super) fn set_kind(&mut self, kind: &str)
    {
        self.kind = kind.to_owned();
    }

    pub(super) fn pick_side(&mut self, side: usize, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.pick = Some(side);
        self.query.update(cx, |query, cx| query.replace_value("", cx));
        self.query.read(cx).focus.clone().focus(window, cx);
    }

    pub(super) fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if let Some(side) = self.pick.take()
        {
            self.side_focus[side].focus(window, cx);
        }
    }

    pub(super) fn set_object(&mut self, id: &str, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if let Some(side) = self.pick
        {
            self.objects[side] = id.to_owned();
        }
        self.close_picker(window, cx);
    }
}
