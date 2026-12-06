//! @brief 저장 목표의 방사 관측 조건을 원래 상태로 읽고 편집한 조건만 보낸다.

use super::{BandDraft, TargetBandView, Workspace, field, label, named_control, project_choices, rows, section_title,
    source_status, text};
use crate::{note::Note, workspace::scroll_focus};
use gpui::{Context, Div, Entity, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*, px, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};

const POLARIZATION: &str = "observation.polarization";
const INPUTS: [(&str, &str, &str); 4] = [
    ("observation.frequency", "관측 주파수", ""),
    ("observation.theta_deg", "관측 theta (+Z 기준)", "°"),
    ("observation.phi_deg", "관측 phi (+X에서 +Y 방향)", "°"),
    ("observation.minimum_gain_dbi", "최소 실현 이득", "dBi"),
];

fn input_text<'a>(fields: &'a Value, key: &str) -> &'a str
{
    field(fields, key).as_str().unwrap_or_default()
}

impl TargetBandView
{
    pub(super) fn render_observation(&self, report: &Value, fields: &Value) -> Div
    {
        let polarization = input_text(fields, POLARIZATION);
        let component = project_choices(fields, POLARIZATION).find(|(key, _)| *key == polarization)
            .map_or("미정", |(_, label)| label);
        let frequency = &report["observation_frequency"];
        div().w_full().flex().flex_col().gap_2().child(section_title("저장된 방사 관측"))
            .child(div().id("target-observation").accessibility_id("target-observation")
                .role(Role::Group).aria_label("관측 주파수·방향·편파와 최소 실현 이득").flex().flex_col().gap_1()
                .p_2().border_1().border_color(rgb(0xd0d8e3))
                .children(INPUTS.into_iter().map(|(key, title, unit)| {
                    let value = input_text(fields, key);
                    let value = if value.is_empty()
                    {
                        "미정".to_owned()
                    }
                    else if unit.is_empty()
                    {
                        value.to_owned()
                    }
                    else
                    {
                        format!("{value} {unit}")
                    };
                    label(format!("target-{key}"), format!("{title} · {value}"))
                }))
                .child(label("target-observation-polarization", format!("편파 · {component}")))
                .when(!frequency.is_null(), |panel| {
                    panel.child(label("target-observation-frequency-status", source_status(text(&frequency["status"])).to_owned()))
                        .children(rows(&frequency["source_refs"]).iter().enumerate().filter_map(|(index, source)| {
                            Some(label(format!("target-observation-frequency-source-{index}"), source.as_str()?.to_owned()))
                        }))
                }))
    }
}

struct ObservationInput
{
    initial: String,
    value: Entity<Note>,
    anchor: ScrollAnchor,
    _scroll_focus: Subscription,
}

pub(super) struct ObservationDraft
{
    inputs: [ObservationInput; INPUTS.len()],
    polarization: String,
    initial_polarization: String,
    choices: Vec<(String, String)>,
    pub(super) actions_anchor: ScrollAnchor,
    _scroll_focus: Subscription,
}

impl ObservationDraft
{
    pub(super) fn new(fields: &Value, reason: &FocusHandle, scroll: ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let polarization = input_text(fields, POLARIZATION).to_owned();
        let choices = project_choices(fields, POLARIZATION).map(|(key, label)| (key.to_owned(), label.to_owned())).collect();
        let inputs = std::array::from_fn(|index| {
            let (key, title, unit) = INPUTS[index];
            let title = if unit.is_empty() { title.to_owned() } else { format!("{title} ({unit})") };
            let initial = input_text(fields, key).to_owned();
            let value = cx.new(|cx| Note::new(format!("target-observation-draft-{key}"), title, cx)
                .with_tab_index(120 + index as isize).with_value(initial.clone()));
            let anchor = ScrollAnchor::for_handle(scroll.clone());
            let scroll_focus = scroll_focus(&value.read(cx).focus.clone(), &anchor, window, cx);
            ObservationInput { initial, value, anchor, _scroll_focus: scroll_focus }
        });
        let actions_anchor = ScrollAnchor::for_handle(scroll);
        let scroll_focus = scroll_focus(reason, &actions_anchor, window, cx);
        inputs[0].value.read(cx).focus.clone().focus(window, cx);
        Self { inputs, initial_polarization: polarization.clone(), polarization, choices, actions_anchor, _scroll_focus: scroll_focus }
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let input_grid = div().flex().flex_wrap().gap_2().children(self.inputs.iter().enumerate().map(|(index, input)| {
            div().id(format!("target-observation-input-{index}")).anchor_scroll(Some(input.anchor.clone()))
                .flex_1().min_w(px(260.)).child(input.value.clone())
        }));
        let choices = div().id("target-observation-draft-choices").accessibility_id("target-observation-draft-choices")
            .role(Role::Group).aria_label("관측 편파").flex().flex_wrap().gap_2()
            .children(self.choices.iter().enumerate().map(|(index, (value, title))| {
                let selected = *value == self.polarization;
                named_control(format!("target-observation-polarization-{index}"), title.clone(), 130 + index as isize)
                    .role(Role::RadioButton).aria_label(format!("관측 편파 {title}")).aria_selected(selected)
                    .aria_toggled(if selected { gpui::accesskit::Toggled::True } else { gpui::accesskit::Toggled::False })
                    .when(selected, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx| view.set_observation_polarization(index, cx)))
            }));
        div().w_full().flex().flex_col().gap_2()
            .child(section_title("방사 관측 초안"))
            .child(label("target-observation-draft-hint", "관측 주파수는 숫자와 단위를 함께 입력하십시오. 예를 들어 2.45 GHz입니다. 빈칸은 미정입니다.".to_owned()))
            .child(input_grid)
            .child(section_title("관측 편파")).child(choices)
    }

    pub(super) fn changes(&self, cx: &Context<Workspace>) -> Result<Map<String, Value>>
    {
        let mut changes = Map::new();
        for (index, input) in self.inputs.iter().enumerate()
        {
            let value = input.value.read(cx).committed_value().map(str::trim)
                .ok_or(Error::Schema("입력 조합을 마친 뒤 방사 관측을 적용하십시오."))?;
            if value != input.initial
            {
                changes.insert(INPUTS[index].0.to_owned(), json!(value));
            }
        }
        if self.polarization != self.initial_polarization
        {
            changes.insert(POLARIZATION.to_owned(), json!(self.polarization));
        }
        Ok(changes)
    }
}

impl Workspace
{
    fn set_observation_polarization(&mut self, index: usize, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            if let Some(observation) = band.draft.as_mut().and_then(BandDraft::observation_mut)
            {
                observation.polarization = observation.choices[index].0.clone();
                band.edit_error = None;
                cx.notify();
            }
        }
    }
}
