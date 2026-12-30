//! @brief 저장 급전의 조건을 수정하고 급전 양식에서 수량 입력과 개정 적용을 공유한다.

use super::{QUANTITIES, Workspace, control, field, label, section_title, text, uuid};
use crate::note::Note;
use gpui::{Context, Div, Entity, KeyDownEvent, SharedString, Subscription, Window, div, prelude::*, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, MoveReceipt, Result};
use uuid::Uuid;
use feedback::{Feedback, Form};

pub(super) mod departure;
pub(super) mod feedback;

pub(super) struct Input
{
    title: SharedString,
    initial: String,
    note: Entity<Note>,
}

impl Input
{
    pub(super) fn new(key: &str, title: String, initial: String, order: isize, cx: &mut Context<Workspace>) -> Self
    {
        let title = SharedString::from(title);
        let note = cx.new(|cx| Note::new(format!("port-draft-{key}"), title.clone(), cx)
            .with_value(initial.clone()).with_tab_index(order));
        Self { title, initial, note }
    }

    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.note.read(cx).focus.clone().focus(window, cx);
    }

    pub(super) fn committed<'a>(&self, cx: &'a Context<Workspace>) -> Result<&'a str>
    {
        self.note.read(cx).committed_value().ok_or(Error::Conflict("급전 입력의 한글 조합을 먼저 마치십시오."))
    }

    pub(super) fn changed<'a>(&self, cx: &'a Context<Workspace>) -> Result<Option<&'a str>>
    {
        let value = self.committed(cx)?;
        Ok((value != self.initial).then_some(value))
    }

    pub(super) fn render(&self) -> Entity<Note>
    {
        self.note.clone()
    }
}

pub(super) enum Quantity
{
    Editable(Input),
    Reference(String),
}

impl Quantity
{
    /// @brief 저장 단위를 표시하고 매개변수 참조 수량은 읽기 전용으로 유지한다.
    pub(super) fn new(port: &Value, key: &str, title: &str, order: isize, cx: &mut Context<Workspace>) -> Self
    {
        let value = field(port, &format!("{key}.value")).as_str().unwrap_or_default();
        let unit = text(field(port, &format!("{key}.unit")));
        if field(port, &format!("{key}.mode")) == "parameter"
        {
            let raw = if value.is_empty() { "미정".to_owned() } else { format!("{value} {unit}") };
            return Self::Reference(format!("{title} · {raw} · 매개변수 참조"));
        }
        Self::Editable(Input::new(key, format!("{title} ({unit})"), value.to_owned(), order, cx))
    }

    pub(super) fn input(&self) -> Option<&Input>
    {
        match self
        {
            Self::Editable(input) => Some(input),
            Self::Reference(_) => None,
        }
    }

    pub(super) fn committed(&self, cx: &Context<Workspace>) -> bool
    {
        self.input().is_none_or(|input| input.committed(cx).is_ok())
    }

    /// @brief 변경한 직접 수량만 전송하고 비운 값은 기존 편집 계약의 미정 모드로 적용한다.
    pub(super) fn write_value(&self, key: &str, values: &mut Map<String, Value>, cx: &Context<Workspace>) -> Result<()>
    {
        if let Some(input) = self.input()
        {
            if let Some(value) = input.changed(cx)?
            {
                values.insert(format!("{key}.mode"), json!(if value.is_empty() { "missing" } else { "value" }));
                if !value.is_empty()
                {
                    values.insert(format!("{key}.value"), json!(value));
                }
            }
        }
        Ok(())
    }

    pub(super) fn render(&self, key: &str) -> Div
    {
        match self
        {
            Self::Editable(input) => div().child(input.render()),
            Self::Reference(value) => div().child(label(format!("port-draft-reference-{key}"), value.clone())),
        }
    }
}

pub(super) struct Draft
{
    id: Uuid,
    revision: Uuid,
    command: Uuid,
    name: String,
    feedback: Feedback,
    rejected: Vec<(usize, String)>,
    _changes: Vec<Subscription>,
    quantities: [Quantity; QUANTITIES.len()],
    reference_plane: Input,
}

impl Draft
{
    fn new(port: &Value, revision: Uuid, window: &mut Window, cx: &mut Context<Workspace>) -> Result<Self>
    {
        let id = uuid(&port["id"]).ok_or(Error::Integrity("편집할 포트의 ID가 없습니다."))?;
        let quantities = std::array::from_fn(|index|
        {
            let (key, title) = QUANTITIES[index];
            Quantity::new(port, key, title, 92 + index as isize, cx)
        });
        let reference = port["reference_plane"].as_str().unwrap_or_default().to_owned();
        let reference_plane = Input::new("reference-plane", "급전 기준면".to_owned(), reference, 95, cx);
        let feedback = Feedback::new(quantities.iter().map(Quantity::input).chain([Some(&reference_plane)]),
            Form::Conditions, 96, window, cx);
        let changes = quantities.iter().filter_map(Quantity::input).chain([&reference_plane])
            .map(|input| cx.observe(&input.render(), |_, _, cx| cx.notify())).collect();
        Ok(Self
        {
            id, revision, command: Uuid::new_v4(), name: text(&port["name"]).to_owned(),
            feedback, quantities, reference_plane, rejected: Vec::new(), _changes: changes,
        })
    }

    fn focus(&self, requested: Option<&str>, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let input = QUANTITIES.iter().zip(&self.quantities)
            .filter(|((key, _), _)| requested.is_none_or(|selected| selected == *key))
            .find_map(|(_, quantity)| quantity.input()).unwrap_or(&self.reference_plane);
        input.focus(window, cx);
    }

    fn values(&self, cx: &Context<Workspace>) -> Result<Value>
    {
        let mut values = Map::new();
        for ((key, _), quantity) in QUANTITIES.into_iter().zip(&self.quantities)
        {
            quantity.write_value(key, &mut values, cx)?;
        }
        if let Some(reference) = self.reference_plane.changed(cx)?
        {
            values.insert("reference_plane".to_owned(), json!(reference));
        }
        if values.is_empty()
        {
            return Err(Error::Conflict("변경할 포트 조건을 입력하십시오."));
        }
        Ok(Value::Object(values))
    }

    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        let error = error.filter(|_| self.current_diagnostic(cx));
        let committed = self.reference_plane.committed(cx).is_ok()
            && self.quantities.iter().all(|quantity| quantity.committed(cx));
        div().w_full().min_w_0().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
            .child(section_title("포트 조건 편집"))
            .child(label("port-draft-identity", format!("{} · {}", self.name, self.id)))
            .children(QUANTITIES.iter().zip(&self.quantities).enumerate().map(|(index, ((key, _), quantity))|
            {
                self.feedback.row(index, quantity.render(key), error)
            }))
            .child(label("port-draft-quantity-hint", "수량을 비워 두면 미정으로 적용합니다.".to_owned()))
            .child(self.feedback.row(QUANTITIES.len(), div().child(self.reference_plane.render()), error))
            .children(self.feedback.alert(None, error))
            .child(div().flex().flex_wrap().gap_2()
                .child(self.feedback.apply.track(control("port-draft-apply", "포트 조건 적용", 96)
                    .on_click(cx.listener(|view, _, window, cx| view.apply_port_draft(window, cx)))))
                .child(self.feedback.cancel.track(control("port-draft-cancel", "취소", 97)
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_port_editor(window, cx))))))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                if committed && event.keystroke.key == "escape"
                {
                    view.cancel_port_editor(window, cx);
                    cx.stop_propagation();
                }
            }))
    }
}

impl Workspace
{
    pub(super) fn begin_port_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.begin_port_draft_at(None, window, cx);
    }

    /// @brief 검사 경로가 가리킨 수량이 있으면 그 입력부터 편집한다.
    pub(super) fn begin_port_draft_at(&mut self, requested: Option<&str>, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            let result = (|| {
                let revision = uuid(&view.report["revision_id"]).ok_or(Error::Integrity("포트의 저장 개정이 없습니다."))?;
                if revision != self.project.head() || revision != self.project.saved_revision()
                {
                    return Err(Error::Conflict("현재 개정을 저장한 뒤 포트 조건을 편집하십시오."));
                }
                let port = super::rows(&view.report["ports"]).iter().find(|port| uuid(&port["id"]) == view.selected)
                    .ok_or(Error::Conflict("편집할 포트를 선택하십시오."))?;
                Draft::new(port, revision, window, cx)
            })();
            match result
            {
                Ok(draft) =>
                {
                    draft.focus(requested, window, cx);
                    view.inspection.set_offset(Default::default());
                    view.draft = Some(draft);
                    view.from_preflight = false;
                    view.error = None;
                    self.scroll.set_offset(Default::default());
                }
                Err(error) => view.error = Some(error.to_string()),
            }
            cx.notify();
        }
    }

    pub(in crate::workspace) fn apply_port_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.port_view.as_ref().and_then(|view| view.draft.as_ref())
        {
            self.apply_port_changes(draft.revision, draft.id, draft.command, draft.values(cx), window, cx);
        }
    }

    /// @brief 급전 편집은 한 번에 개정 하나를 적용하고 공통 저장으로 넘긴다.
    pub(super) fn apply_port_changes(&mut self, revision: Uuid, id: Uuid, command: Uuid, values: Result<Value>,
        window: &mut Window, cx: &mut Context<Self>)
    {
        let result = values.and_then(|values| self.project.apply_desktop_port_properties(revision, id, command, &values));
        self.finish_port_apply(result, id, window, cx);
    }

    pub(super) fn finish_port_apply(&mut self, result: Result<MoveReceipt>, id: Uuid,
        window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            match result
            {
                Ok(receipt) =>
                {
                    view.draft = None;
                    view.terminal_draft = None;
                    view.region_draft = None;
                    view.excitation_draft = None;
                    view.binding_draft = None;
                    view.from_preflight = false;
                    self.pending_port = Some(super::change_review::PendingPort::new(&self.project, &view.report, receipt.new_revision, id));
                    view.review_open = false;
                    view.error = None;
                    self.error = self.sync_design(false).err().map(|error| error.to_string());
                    if let Some(focus) = &self.board_save_focus
                    {
                        focus.focus(window, cx);
                    }
                }
                Err(error) =>
                {
                    if let Some(draft) = &mut view.terminal_draft
                    {
                        draft.reject(window, cx);
                    }
                    if let Some(draft) = &mut view.excitation_draft
                    {
                        view.error = Some(draft.reject(id, &error, window, cx));
                        cx.notify();
                        return;
                    }
                    view.error = Some(if let Some(draft) = &mut view.region_draft
                    {
                        draft.reject(id, &error, window, cx)
                    }
                    else if let Some(draft) = view.draft.as_mut().filter(|draft| draft.id == id)
                    {
                        draft.reject(id, &error, window, cx)
                    }
                    else
                    {
                        error.to_string()
                    });
                }
            }
            cx.notify();
        }
    }
}
