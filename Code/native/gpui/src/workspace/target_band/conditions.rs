//! @brief 저장 목표의 포트, 기준 임피던스와 기준면을 조회하고 같은 편집 명령에 전달한다.

use super::{BandDraft, TargetBandView, Workspace, edit::write_quantity_value, field, label, named_control, project_field, rows,
    section_title, source_status, text};
use crate::{note::Note, workspace::scroll_focus};
use gpui::{Context, Div, Entity, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};

const PORT: &str = "port_id";
const PLANE: &str = "reference_plane";
const IMPEDANCE: &str = "reference_impedance";

fn input_text<'a>(fields: &'a Value, key: &str) -> &'a str
{
    field(fields, key).as_str().unwrap_or_default()
}

fn port_options(fields: &Value) -> impl Iterator<Item = (&str, &str)>
{
    rows(&project_field(fields, PORT)["choices"]).iter().filter_map(|row| {
        Some((row["value"].as_str()?, row["label"].as_str()?))
    })
}

impl TargetBandView
{
    pub(super) fn render_conditions(&self, fields: &Value) -> Div
    {
        let port_id = input_text(fields, PORT);
        let port = port_options(fields).find(|(id, _)| *id == port_id).map_or("미정", |(_, name)| name);
        let plane = input_text(fields, PLANE);
        let value = input_text(fields, "reference_impedance.value");
        let impedance = if value.is_empty() { "미정".to_owned() } else { format!("{value} Ω") };
        let status = source_status(text(field(fields, "reference_impedance.status")));
        div().w_full().flex().flex_col().gap_2().child(section_title("저장된 평가 조건"))
            .child(div().id("target-criteria-conditions").accessibility_id("target-criteria-conditions")
                .role(Role::Group).aria_label("평가 포트와 기준 임피던스·기준면").flex().flex_col().gap_1()
                .p_2().border_1().border_color(rgb(0xd0d8e3))
                .child(label("target-condition-port", format!("평가 포트 · {port}")))
                .child(label("target-condition-impedance", format!("기준 임피던스 · {impedance}")))
                .when(!value.is_empty(), |panel| panel.child(label("target-condition-impedance-state", status.to_owned())))
                .child(label("target-condition-plane", format!("기준면 · {}", if plane.is_empty() { "미정" } else { plane })))
                .children(rows(field(fields, "reference_impedance.source_refs")).iter().enumerate().filter_map(|(index, source)| {
                    Some(label(format!("target-condition-impedance-source-{index}"), source.as_str()?.to_owned()))
                })))
    }
}

struct Port
{
    id: String,
    name: String,
    focus: FocusHandle,
}

pub(super) struct ConditionsDraft
{
    initial_port: String,
    port: String,
    options: Vec<Port>,
    initial_impedance: String,
    impedance: Entity<Note>,
    initial_plane: String,
    plane: Entity<Note>,
    inputs_anchor: ScrollAnchor,
    pub(super) actions_anchor: ScrollAnchor,
    _scroll_focus: [Subscription; 3],
}

impl ConditionsDraft
{
    pub(super) fn new(fields: &Value, reason: &FocusHandle, scroll: ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let port = input_text(fields, PORT).to_owned();
        let options = port_options(fields).map(|(id, name)| Port {
            id: id.to_owned(), name: name.to_owned(), focus: cx.focus_handle().tab_index(120).tab_stop(true),
        }).collect::<Vec<_>>();
        let initial_impedance = input_text(fields, "reference_impedance.value").to_owned();
        let impedance = cx.new(|cx| Note::new("target-condition-draft-impedance", "기준 임피던스 (Ω)", cx)
            .with_tab_index(150).with_value(initial_impedance.clone()));
        let initial_plane = input_text(fields, PLANE).to_owned();
        let plane = cx.new(|cx| Note::new("target-condition-draft-plane", "기준면", cx)
            .with_tab_index(151).with_value(initial_plane.clone()));
        let inputs_anchor = ScrollAnchor::for_handle(scroll.clone());
        let actions_anchor = ScrollAnchor::for_handle(scroll);
        let impedance_focus = impedance.read(cx).focus.clone();
        let plane_focus = plane.read(cx).focus.clone();
        let scroll_focus = [
            scroll_focus(&impedance_focus, &inputs_anchor, window, cx),
            scroll_focus(&plane_focus, &inputs_anchor, window, cx),
            scroll_focus(reason, &actions_anchor, window, cx),
        ];
        let focus = options.iter().find(|option| option.id == port).or_else(|| options.first())
            .map_or(&impedance_focus, |option| &option.focus);
        focus.focus(window, cx);
        Self { initial_port: port.clone(), port, options, initial_impedance, impedance, initial_plane, plane,
            inputs_anchor, actions_anchor, _scroll_focus: scroll_focus }
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let ports = div().id("target-condition-draft-ports").accessibility_id("target-condition-draft-ports")
            .role(Role::Group).aria_label("평가 포트").flex().flex_wrap().gap_2()
            .children(self.options.iter().enumerate().map(|(index, choice)| {
                let selected = choice.id == self.port;
                named_control(format!("target-condition-port-{index}"), choice.name.clone(), 120).track_focus(&choice.focus)
                    .role(Role::RadioButton).aria_label(format!("평가 포트 {}", choice.name)).aria_selected(selected)
                    .aria_toggled(if selected { gpui::accesskit::Toggled::True } else { gpui::accesskit::Toggled::False })
                    .when(selected, |button| button.bg(rgb(0xdceaf8))).when(!choice.id.is_empty(), |button| button.aria_description(choice.id.clone()))
                    .on_click(cx.listener(move |view, _, _, cx| view.set_target_condition_port(index, cx)))
            }));
        div().w_full().flex().flex_col().gap_2().child(section_title("평가 포트")).child(ports)
            .child(div().id("target-condition-draft-inputs").anchor_scroll(Some(self.inputs_anchor.clone())).flex().flex_col().gap_2()
                .child(self.impedance.clone()).child(self.plane.clone()))
            .child(label("target-condition-draft-hint", "기준 임피던스 또는 기준면을 비우면 미정으로 저장합니다.".to_owned()))
    }

    pub(super) fn changes(&self, cx: &Context<Workspace>) -> Result<Map<String, Value>>
    {
        let mut changes = Map::new();
        if self.initial_port != self.port
        {
            changes.insert(PORT.to_owned(), json!(self.port));
        }
        let impedance = self.impedance.read(cx).committed_value().map(str::trim)
            .ok_or(Error::Schema("기준 임피던스의 입력 조합을 마치십시오."))?;
        if impedance != self.initial_impedance
        {
            write_quantity_value(&mut changes, IMPEDANCE, &self.initial_impedance, impedance);
        }
        let plane = self.plane.read(cx).committed_value().map(str::trim)
            .ok_or(Error::Schema("기준면의 입력 조합을 마치십시오."))?;
        if plane != self.initial_plane
        {
            changes.insert(PLANE.to_owned(), json!(plane));
        }
        Ok(changes)
    }
}

impl Workspace
{
    fn set_target_condition_port(&mut self, index: usize, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            if let Some(conditions) = band.draft.as_mut().and_then(BandDraft::conditions_mut)
            {
                conditions.port = conditions.options[index].id.clone();
                band.edit_error = None;
                cx.notify();
            }
        }
    }
}
