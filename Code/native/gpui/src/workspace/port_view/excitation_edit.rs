//! @brief 저장 급전의 방향 성분과 극성을 같은 포트 개정에서 편집한다.

use super::{Workspace, control, field, label, named_control, rows, section_title, text, uuid};
use super::edit::Input;
use gpui::{Context, Div, FocusHandle, KeyDownEvent, Role, Window, div, prelude::*, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

const AXES: [(&str, &str); 3] = [("direction.0", "X"), ("direction.1", "Y"), ("direction.2", "Z")];
const POLARITIES: [(i8, &str); 2] = [(1, "+1"), (-1, "-1")];

pub(super) fn summary(port: &Value) -> Div
{
    let polarity = if field(port, "polarity") == "1" { "+1" } else { text(field(port, "polarity")) };
    let direction = AXES.map(|(key, _)| text(field(port, key)));
    div().flex().flex_col().gap_1().child(label("port-definition-polarity", format!("극성 · {polarity}")))
        .child(label("port-definition-direction", format!("여기 방향 · X {} · Y {} · Z {}",
            direction[0], direction[1], direction[2])))
}

#[derive(Clone, Copy)]
pub(super) enum ExcitationInput
{
    Direction,
    Polarity,
}

pub(super) struct ExcitationDraft
{
    id: Uuid,
    revision: Uuid,
    command: Uuid,
    name: String,
    direction: [Input; 3],
    initial_polarity: Option<i8>,
    polarity: Option<i8>,
    polarity_focus: [FocusHandle; 2],
}

impl ExcitationDraft
{
    fn new(port: &Value, revision: Uuid, cx: &mut Context<Workspace>) -> Result<Self>
    {
        let id = uuid(&port["id"]).ok_or(Error::Integrity("편집할 포트의 ID가 없습니다."))?;
        let direction = std::array::from_fn(|index| {
            let (key, axis) = AXES[index];
            let value = field(port, key).as_str().unwrap_or_default().to_owned();
            Input::new(key, format!("여기 방향 {axis}"), value, 92 + index as isize, cx)
        });
        let polarity = field(port, "polarity").as_str().and_then(|value| value.parse().ok());
        Ok(Self { id, revision, command: Uuid::new_v4(), name: text(&port["name"]).to_owned(),
            direction, initial_polarity: polarity, polarity,
            polarity_focus: [95, 96].map(|order| cx.focus_handle().tab_index(order).tab_stop(true)) })
    }

    fn focus(&self, field: ExcitationInput, window: &mut Window, cx: &mut Context<Workspace>)
    {
        match field
        {
            ExcitationInput::Direction => self.direction[0].focus(window, cx),
            ExcitationInput::Polarity =>
            {
                let index = POLARITIES.iter().position(|(value, _)| Some(*value) == self.polarity).unwrap_or(0);
                self.polarity_focus[index].focus(window, cx);
            }
        }
    }

    fn values(&self, cx: &Context<Workspace>) -> Result<Value>
    {
        let mut values = Map::new();
        for ((key, _), input) in AXES.iter().zip(&self.direction)
        {
            if let Some(value) = input.changed(cx)?
            {
                values.insert((*key).to_owned(), json!(value));
            }
        }
        if let Some(polarity) = self.polarity.filter(|_| self.polarity != self.initial_polarity)
        {
            values.insert("polarity".to_owned(), json!(polarity.to_string()));
        }
        if values.is_empty()
        {
            return Err(Error::Conflict("변경할 여기 방향 또는 극성을 입력하십시오."));
        }
        Ok(Value::Object(values))
    }

    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        let committed = self.direction.iter().all(|input| input.committed(cx).is_ok());
        div().w_full().min_w_0().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
            .child(section_title("여기 방향과 극성 편집"))
            .child(label("port-excitation-draft-identity", format!("{} · {}", self.name, self.id)))
            .child(label("port-excitation-draft-hint", "여기 방향은 길이가 1인 벡터로 입력하십시오.".to_owned()))
            .child(label("port-excitation-solver-support", "현재 PCB 해석의 지원 범위는 +Z 방향과 +1 극성입니다.".to_owned()))
            .children(self.direction.iter().map(Input::render))
            .child(div().id("port-excitation-polarity-group").accessibility_id("port-excitation-polarity-group")
                .role(Role::Group).aria_label("급전 극성").flex().flex_wrap().gap_2()
                .child(section_title("극성"))
                .children(POLARITIES.iter().enumerate().map(|(index, &(polarity, title))| {
                    let selected = self.polarity == Some(polarity);
                    named_control(format!("port-excitation-polarity-{index}"), title, 95 + index as isize)
                        .role(Role::RadioButton).aria_label(format!("극성 {title}")).aria_selected(selected)
                        .track_focus(&self.polarity_focus[index])
                        .when(selected, |option| option.bg(rgb(0xdceaf8)))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(draft) = view.port_view.as_mut().and_then(|view| view.excitation_draft.as_mut())
                            {
                                draft.polarity = Some(polarity);
                                cx.notify();
                            }
                        }))
                })))
            .when_some(error, |panel, error| panel.child(div().id("port-excitation-draft-error")
                .accessibility_id("port-excitation-draft-error").role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("port-excitation-draft-apply", "여기 방향과 극성 적용", 97)
                    .on_click(cx.listener(|view, _, window, cx| view.apply_port_excitation_draft(window, cx))))
                .child(control("port-excitation-draft-cancel", "취소", 98)
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_port_excitation_draft(window, cx)))))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                if committed && event.keystroke.key == "escape"
                {
                    view.cancel_port_excitation_draft(window, cx);
                    cx.stop_propagation();
                }
            }))
    }
}

impl Workspace
{
    /// @brief 같은 저장 개정의 급전으로 초안을 열고 요청한 입력에 초점을 둔다.
    pub(super) fn begin_port_excitation_draft(&mut self, field: ExcitationInput, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            let result = (|| {
                let revision = uuid(&view.report["revision_id"]).ok_or(Error::Integrity("포트의 저장 개정이 없습니다."))?;
                if revision != self.project.head() || revision != self.project.saved_revision()
                {
                    return Err(Error::Conflict("현재 개정을 저장한 뒤 여기 방향과 극성을 편집하십시오."));
                }
                let port = rows(&view.report["ports"]).iter().find(|port| uuid(&port["id"]) == view.selected)
                    .ok_or(Error::Conflict("편집할 포트를 선택하십시오."))?;
                ExcitationDraft::new(port, revision, cx)
            })();
            match result
            {
                Ok(draft) =>
                {
                    draft.focus(field, window, cx);
                    view.excitation_draft = Some(draft);
                    view.from_preflight = false;
                    view.error = None;
                    self.scroll.set_offset(Default::default());
                }
                Err(error) => view.error = Some(error.to_string()),
            }
            cx.notify();
        }
    }

    fn apply_port_excitation_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.port_view.as_ref().and_then(|view| view.excitation_draft.as_ref())
        {
            self.apply_port_changes(draft.revision, draft.id, draft.command, draft.values(cx), window, cx);
        }
    }

    fn cancel_port_excitation_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            view.excitation_draft = None;
            view.error = None;
            if view.from_preflight
            {
                view.from_preflight = false;
                view.preflight.input_focus.focus(window, cx);
                self.scroll.scroll_to_bottom();
            }
            else
            {
                view.excitation_focus.focus(window, cx);
                self.scroll.set_offset(Default::default());
            }
            cx.notify();
        }
    }
}
