//! @brief 저장 급전의 방향 성분과 극성을 같은 포트 개정에서 편집한다.

use super::{FocusTarget, Workspace, control, field, label, named_control, rows, section_title, text, uuid};
use super::edit::{Input, feedback::{Feedback, Form}};
use actions::Action;
use gpui::{Context, Div, Role, Window, div, prelude::*, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

mod actions;
mod departure;

pub(super) const AXES: [(&str, &str); 3] = [("direction.0", "X"), ("direction.1", "Y"), ("direction.2", "Z")];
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
    generation: Uuid,
    feedback: Feedback,
    rejected_direction: Option<[String; 3]>,
    initial_polarity: Option<i8>,
    polarity: Option<i8>,
    polarity_focus: [FocusTarget; 2],
}

impl ExcitationDraft
{
    fn new(port: &Value, revision: Uuid, window: &mut Window, cx: &mut Context<Workspace>) -> Result<Self>
    {
        let id = uuid(&port["id"]).ok_or(Error::Integrity("편집할 포트의 ID가 없습니다."))?;
        let direction = std::array::from_fn(|index|
        {
            let (key, axis) = AXES[index];
            let value = field(port, key).as_str().unwrap_or_default().to_owned();
            Input::new(key, format!("여기 방향 {axis}"), value, 92 + index as isize, cx)
        });
        let polarity = field(port, "polarity").as_str().and_then(|value| value.parse().ok());
        let feedback = Feedback::new(direction.iter().map(Some), Form::Excitation, 97, window, cx);
        Ok(Self
        {
            id, revision, command: Uuid::new_v4(), name: text(&port["name"]).to_owned(),
            generation: Uuid::new_v4(), feedback, rejected_direction: None,
            direction, initial_polarity: polarity, polarity,
            polarity_focus: [95, 96].map(|order| FocusTarget::port(order, window, cx)),
        })
    }

    /// @brief 극성이 미정이면 첫 선택지에 초점만 두고 값을 채택하지 않는다.
    fn polarity_index(&self) -> usize
    {
        POLARITIES.iter().position(|(value, _)| Some(*value) == self.polarity).unwrap_or(0)
    }

    fn focus(&self, field: ExcitationInput, window: &mut Window, cx: &mut Context<Workspace>)
    {
        match field
        {
            ExcitationInput::Direction => self.direction[0].focus(window, cx),
            ExcitationInput::Polarity => self.polarity_focus[self.polarity_index()].focus(window, cx),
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
        let error = error.filter(|_| self.current_diagnostic(cx));
        let apply = control("port-excitation-draft-apply", "적용", 97).aria_label("여기 방향과 극성 적용");
        let cancel = control("port-excitation-draft-cancel", "취소", 98);
        let panel = div().id(format!("port-excitation-{}", self.generation))
            .w_full().min_w_0().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
            .child(section_title("여기 방향과 극성 편집"))
            .child(label("port-excitation-draft-identity", format!("{} · {}", self.name, self.id)))
            .child(label("port-excitation-draft-hint", "길이가 1인 방향 벡터를 입력하십시오.".to_owned()))
            .child(label("port-excitation-solver-support", "PCB 해석은 +Z 방향과 +1 극성만 지원합니다.".to_owned()))
            .children(self.direction.iter().enumerate().map(|(index, input)|
            {
                self.feedback.row(index, div().child(input.render()), error)
            }))
            .child(div().id("port-excitation-polarity-group").accessibility_id("port-excitation-polarity-group")
                .role(Role::Group).aria_label("급전 극성").flex().flex_wrap().gap_2()
                .child(section_title("극성"))
                .children(POLARITIES.iter().enumerate().map(|(index, &(polarity, title))|
                {
                    let selected = self.polarity == Some(polarity);
                    let caption = if selected { format!("✓ {title}") } else { title.to_owned() };
                    let name = if selected { format!("극성 {title} · 선택됨") } else { format!("극성 {title}") };
                    let button = named_control(format!("port-excitation-polarity-{index}"), caption, 95 + index as isize)
                        .role(Role::RadioButton).aria_label(name).aria_selected(selected)
                        .when(selected, |option| option.bg(rgb(0xdceaf8)));
                    self.polarity_focus[index].track(self.bind(button, Action::Polarity(polarity), cx))
                })))
            .children(self.feedback.alert(None, error))
            .child(div().flex().flex_wrap().gap_2()
                .child(self.feedback.apply.track(self.bind(apply, Action::Apply, cx)))
                .child(self.feedback.cancel.track(self.bind(cancel, Action::Cancel, cx))));
        div().min_w_0().w_full().child(self.bind_escape(panel, cx))
    }
}

impl Workspace
{
    /// @brief 같은 저장 개정의 급전으로 초안을 열고 요청한 입력에 초점을 둔다.
    pub(super) fn begin_port_excitation_draft(&mut self, field: ExcitationInput, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.has_input_review() || self.port_view.as_ref().is_some_and(|view| view.editing())
        {
            return;
        }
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
                ExcitationDraft::new(port, revision, window, cx)
            })();
            match result
            {
                Ok(draft) =>
                {
                    view.inspection.set_offset(Default::default());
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

    /// @brief 직접 적용과 이탈 확인에서 같은 개정 및 명령으로 편집한 값만 전달한다.
    pub(super) fn apply_port_excitation_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.port_view.as_ref().and_then(|view| view.excitation_draft.as_ref())
        {
            self.apply_port_changes(draft.revision, draft.id, draft.command, draft.values(cx), window, cx);
        }
    }
}
