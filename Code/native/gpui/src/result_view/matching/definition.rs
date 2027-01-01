//! @brief 외부 회로 정의의 사용자 초안과 검토·적용 수명을 관리한다.

use gpui::{App, Context, Div, ScrollHandle, Subscription, Window, div, prelude::*};
use serde_json::{Value, json};
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

use super::{array, connection_name, state_name, status, summary};
use crate::result_view::measurement::editor::{Input, Review, focus, reveal_focus};
use crate::workspace::{FocusTarget, Workspace, control, section_title};

mod discard;
mod feedback;
mod live;
mod row;

const ELEMENT_LIMIT: usize = 16;
const ELEMENTS_TAB: isize = 100;
const REVIEW_TAB: isize = ELEMENTS_TAB + 1;
const APPLY_TAB: isize = REVIEW_TAB + 1;
const CANCEL_TAB: isize = APPLY_TAB + 1;
const CONNECTIONS: &[&str] = &["series", "shunt"];
const STATES: &[&str] = &["connected", "open", "short", "dnp"];

/// @brief 화면에 다시 표시한 요청과 검토한 회로를 한 번 게시하는 명령을 구분한다.
struct Requests
{
    command: Uuid,
    controls: Uuid,
}

impl Requests
{
    fn new() -> Self
    {
        Self { command: Uuid::new_v4(), controls: Uuid::new_v4() }
    }

    fn renew(&mut self)
    {
        self.controls = Uuid::new_v4();
    }
}

pub(super) struct Draft
{
    revision: Uuid,
    requests: Requests,
    original: Value,
    title: Input,
    definition_name: Input,
    input_plane: Input,
    load_plane: Input,
    elements: Vec<Element>,
    next_position: usize,
    _changes: [Subscription; 4],
    initial: Option<Value>,
    confirmation: Option<discard::Confirmation>,
    add: [FocusTarget; 3],
    jump: [FocusTarget; ELEMENT_LIMIT],
    cancel: FocusTarget,
    check: FocusTarget,
    apply: FocusTarget,
    review: Option<Review>,
}

struct Element
{
    original: Value,
    position: usize,
    name: Input,
    value: Input,
    displayed: Value,
    initial_text: String,
    rejected: Option<feedback::Rejection>,
    controls: [FocusTarget; 11],
    _changes: [Subscription; 2],
}

impl Draft
{
    /// @brief 이전에 열어 본 회로는 빈 초안의 출처가 될 수 없다.
    pub(super) fn copied_from(&self, record: &Value) -> bool
    {
        !self.original.is_null() && self.original == record["definition"]
    }

    /// @brief 삭제 확인 중에도 편집 중인 소자의 수를 알린다.
    pub(super) fn element_count(&self) -> usize
    {
        self.elements.len()
    }

    pub(super) fn entry_focus(&self, cx: &App) -> gpui::FocusHandle
    {
        self.confirmation.as_ref().map_or_else(|| self.title.handle(cx), discard::Confirmation::entry_focus)
    }

    fn open(record: Option<&Value>, project: &Project, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let empty = Value::Null;
        let record = record.unwrap_or(&empty);
        let original = record["definition"].clone();
        let elements = array(&original["elements"]).iter().zip(array(&record["display"]["elements"])).enumerate()
            .map(|(position,(source,display))| Element::from(source.clone(), display["value_text"].as_str().unwrap_or_default(),
                position, scroll, window, cx)).collect::<Vec<_>>();
        let next_position = elements.len();
        let name = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let title = Input::new("matching-name","저장할 회로 이름",name(&record["name"]),51,scroll,window,cx);
        let definition_name = Input::new("matching-definition-name","회로 정의의 이름",name(&original["name"]),52,scroll,window,cx);
        let input_plane = Input::new("matching-input-plane","회로 입력 기준면",name(&original["input_reference_plane"]),53,scroll,window,cx);
        let load_plane = Input::new("matching-load-plane","부하 기준면",name(&original["load_reference_plane"]),54,scroll,window,cx);
        let changes = [&title, &definition_name, &input_plane, &load_plane].map(|item| item.observe_change(cx, live::changed));
        let mut draft = Self
        {
            revision: project.head(), requests: Requests::new(), original, title, definition_name,
            input_plane, load_plane, elements, next_position, _changes: changes,
            add: std::array::from_fn(|index| FocusTarget::new(60 + index as isize, window, cx)),
            jump: std::array::from_fn(|index| FocusTarget::new(65 + index as isize, window, cx)),
            initial: None, confirmation: None, cancel: FocusTarget::new(CANCEL_TAB, window, cx),
            check: FocusTarget::new(REVIEW_TAB, window, cx),
            apply: FocusTarget::new(APPLY_TAB, window, cx), review: None,
        };
        draft.initial = draft.snapshot(cx);
        draft
    }

    fn request(&self, cx: &App) -> Result<Value>
    {
        let name = self.title.value(cx)?;
        let definition_name = self.definition_name.value(cx)?;
        let mut original = self.original.clone();
        if original.is_null()
        {
            original = json!({"schema":"rfad.ideal-rlc/0.1","em_scope":"outside_em","source_refs":[],"assumptions":[]});
        }
        original["name"] = if definition_name.is_empty()
        {
            json!(name)
        }
        else
        {
            json!(definition_name)
        };
        original["input_reference_plane"] = optional(self.input_plane.value(cx)?);
        original["load_reference_plane"] = optional(self.load_plane.value(cx)?);
        original["elements"] = json!(self.elements.iter().map(|row| row.request(cx)).collect::<Result<Vec<_>>>()?);
        Ok(json!({"expected_revision":self.revision,"operation":"circuit_save","parameters":{"name":name,"definition":original}}))
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        if let Some(dialog) = &self.confirmation
        {
            return dialog.render(cx);
        }
        let command = self.requests.controls;
        let review_hash = self.review.as_ref().and_then(|review| review.candidate["review_hash"].as_str()).map(str::to_owned);
        div().w_full().min_w_0().child(div().id(format!("matching-form-{command}"))
            .tab_group().tab_index(51).tab_stop(false)
            .w_full().min_w_0().flex().flex_col().gap_2().child(section_title("회로 구성 · 새 정의"))
            .child(self.preview(cx))
            .child(div().flex().gap_2().child(self.title.render()).child(self.definition_name.render()))
            .child(div().flex().gap_2().child(self.input_plane.render()).child(self.load_plane.render()))
            .when(self.elements.len() < ELEMENT_LIMIT, |panel| panel.child(div().flex().flex_wrap().gap_2()
                .children([("matching-add-r","저항 추가","R"),("matching-add-l","인덕터 추가","L"),
                    ("matching-add-c","커패시터 추가","C")].into_iter().enumerate().map(|(index,(id,label,kind))|
                    {
                        self.add[index].track(control(id,label,60 + index as isize)
                            .on_click(cx.listener(move |workspace, _, window, cx| add(workspace, command, kind, window, cx))))
                    }))))
            // 소자를 지웠다가 추가해도 고정 번호에 따른 행 순서는 이 그룹 안에서만 사용한다.
            .when(!self.elements.is_empty(), |panel| panel.child(div().id("matching-rows")
                .tab_group().tab_index(ELEMENTS_TAB).tab_stop(false)
                .w_full().min_w_0().flex().flex_col().gap_2()
                .children(self.elements.iter().enumerate().map(|(index,element)| element.render(index, command, cx)))))
            .child(div().flex().flex_wrap().gap_2()
                .child(self.check.track_section(control("matching-review","회로 정의 검토",REVIEW_TAB)
                    .on_click(cx.listener(move |workspace, _, window, cx| review(workspace, command, window, cx)))))
                .when(self.review.as_ref().is_some_and(|review| review.candidate["can_apply"] == true), |line| line.child(
                    self.apply.track_section(control("matching-apply","검토한 회로 적용",APPLY_TAB)
                        .on_click(cx.listener(move |workspace, _, window, cx|
                        {
                            apply(workspace, command, review_hash.as_deref(), window, cx);
                        }))),
                ))
                .child(self.cancel.track(control("matching-cancel", "회로 작성 취소", CANCEL_TAB)
                    .on_click(cx.listener(move |workspace, _, window, cx|
                    {
                        discard::request(workspace, command, None, window, cx);
                    })))))
            .when_some(self.review.as_ref().filter(|review| review.candidate["can_apply"] == true), |panel, review|
            {
                panel.child(section_title("회로 정의 후보")).child(summary(&review.candidate["circuit_display"]))
            }))
    }
}

impl Element
{
    fn from(original: Value, text: &str, position: usize, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let label = format!("{}번 소자", position + 1);
        let base = 100 + 16 * position as isize;
        let name = Input::new(format!("matching-element-{position}-name"),format!("{label} 이름"),
            original["name"].as_str().unwrap_or_default().to_owned(),base,scroll,window,cx);
        let value = Input::new(format!("matching-element-{position}-value"),format!("{label} 값"),text.to_owned(),base+1,scroll,window,cx);
        let displayed = original["value"].clone();
        let changes = [&name, &value].map(|input| input.observe_change(cx, live::changed));
        let controls = std::array::from_fn(|index| FocusTarget::new(base + 2 + index as isize, window, cx));
        Self
        {
            original, position, name, value, displayed, initial_text: text.to_owned(),
            rejected: None, controls, _changes: changes,
        }
    }

    fn quantity(&self, cx: &App) -> Result<Value>
    {
        let value = self.value.value(cx)?;
        if value == self.initial_text
        {
            return Ok(self.displayed.clone());
        }
        Ok(json!({"text":value,"unit":self.displayed["display_unit"],"source_refs":self.displayed["source_refs"]}))
    }

    fn request(&self, cx: &App) -> Result<Value>
    {
        let mut original = self.original.clone();
        original["name"] = json!(self.name.value(cx)?);
        original["value"] = self.quantity(cx)?;
        Ok(original)
    }
}

pub(super) fn begin(workspace: &mut Workspace, request: Uuid, copy: bool, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.update_results(|view, project|
    {
        let matching = &mut view.matching;
        if matching.page != super::Page::Setup || matching.has_draft() || matching.coupling.input_request() != request
        {
            return None;
        }
        let template = if copy
        {
            Some(matching.selected()?)
        }
        else
        {
            None
        };
        let draft = Draft::open(template,project,&scroll,window,cx);
        let handle = draft.title.handle(cx);
        reveal_focus(handle.clone(),draft.title.anchor.clone(),window,cx);
        matching.coupling.renew_input();
        matching.draft = Some(draft);
        matching.notice = None;
        Some(handle)
    }).flatten();
    focus(next,window,cx);
}

fn add(workspace: &mut Workspace, command: Uuid, kind: &'static str, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.update_results(|view, _|
    {
        let draft = view.matching.draft.as_mut().filter(|draft| draft.active(command))?;
        if draft.elements.len() >= ELEMENT_LIMIT || draft.composing(cx)
        {
            return None;
        }
        let position = draft.next_position;
        draft.next_position += 1;
        let (dimension,units) = component(kind);
        let unit = units[0];
        let source = json!({"id":Uuid::new_v4(),"name":format!("{kind}{}",position+1),"kind":kind,
            "connection":"series","state":"connected","source_refs":[],
            "value":{"value_si":null,"dimension":dimension,"display_unit":unit,"status":"missing","source_refs":[]}});
        let form = Element::from(source,"",position,&scroll,window,cx);
        let handle = form.value.handle(cx);
        reveal_focus(handle.clone(),form.value.anchor.clone(),window,cx);
        draft.requests.renew();
        draft.elements.push(form);
        draft.review = None;
        view.matching.notice = None;
        Some(handle)
    }).flatten();
    focus(next,window,cx);
}

fn change_unit(workspace: &mut Workspace, target: discard::Target, unit: &'static str, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.update_results(|view, project|
    {
        let matching = &mut view.matching;
        let draft = matching.draft.as_mut().filter(|draft| draft.active(target.command) && target.current(draft))?;
        if draft.composing(cx)
        {
            matching.notice = Some(("조합 중인 입력을 확정한 뒤 단위를 바꾸십시오.".to_owned(), true));
            return None;
        }
        let row = draft.elements.get_mut(target.index)?;
        match row.convert(project, draft.revision, unit, cx)
        {
            Ok(value) =>
            {
                let position = row.position;
                let text = value["text"].as_str().unwrap_or_default().to_owned();
                row.value = Input::new(format!("matching-element-{position}-value"),format!("{}번 소자 값", position+1),
                    text.clone(),101 + 16 * position as isize,&scroll,window,cx);
                row._changes[1] = row.value.observe_change(cx, live::changed);
                row.displayed = value["quantity"].clone();
                draft.requests.renew();
                draft.review = None;
                row.initial_text = text;
                row.refresh_rejection(project, draft.revision, cx);
                matching.notice = None;
                let handle = row.value.handle(cx);
                reveal_focus(handle.clone(),row.value.anchor.clone(),window,cx);
                Some(handle)
            }
            Err(error) =>
            {
                if let Some(handle) = row.reject_conversion(&error, window, cx)
                {
                    draft.review = None;
                    matching.notice = None;
                    return Some(handle);
                }
                matching.notice = Some((crate::core_display::error(&error), true));
                None
            }
        }
    }).flatten();
    focus(next,window,cx);
}

fn review(workspace: &mut Workspace, command: Uuid, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view, project|
    {
        let matching = &mut view.matching;
        let draft = matching.draft.as_mut().filter(|draft| draft.active(command))?;
        if draft.composing(cx)
        {
            matching.notice = Some(("한글 조합을 마친 뒤 다시 시도하십시오.".into(), true));
            return None;
        }
        draft.requests.renew();
        draft.review = None;
        matching.notice = None;
        let outcome = draft.request(cx).and_then(|input|
        {
            let candidate = project.preview_network_edit(&input)?;
            if candidate["can_apply"] != true
            {
                let problem = &candidate["issues"][0];
                if let Some(handle) = draft.reject_quantity(problem, project, window, cx)
                {
                    return Ok(Some(handle));
                }
                let code = problem["code"].as_str().unwrap_or("E_SCHEMA");
                let message = problem["message"].as_str().unwrap_or("회로 정의를 검토할 수 없습니다.");
                matching.notice = Some((format!("{} ({code})", crate::core_display::message(message)), true));
                return Ok(None);
            }
            draft.review = Some(Review {input,candidate});
            Ok(Some(draft.apply.handle()))
        });
        match outcome
        {
            Ok(next) => next,
            Err(error) =>
            {
                matching.notice = Some((crate::core_display::error(&error), true));
                None
            }
        }
    }).flatten();
    focus(next,window,cx);
}

fn apply(workspace: &mut Workspace, command: Uuid, review_hash: Option<&str>, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|view, project|
    {
        let matching = &mut view.matching;
        let draft = matching.draft.as_mut().filter(|draft| draft.active(command))?;
        if draft.composing(cx)
        {
            matching.notice = Some(("한글 조합을 마친 뒤 다시 시도하십시오.".into(), true));
            return None;
        }
        let reviewed = draft.review.take_if(|review|
        {
            review_hash.is_some() && review.candidate["review_hash"].as_str() == review_hash
        })?;
        let published = draft.request(cx).and_then(|input|
        {
            if input != reviewed.input
            {
                return Err(Error::Conflict("검토 후 회로 입력이 바뀌었습니다. 다시 검토하십시오."));
            }
            let hash = reviewed.candidate["review_hash"].as_str().ok_or(Error::Conflict("적용할 회로 검토 해시가 없습니다."))?;
            project.apply_circuit_definition_review(&input,hash,draft.requests.command)
        });
        match published
        {
            Ok(result) =>
            {
                matching.selected = result["circuit_id"].clone();
                matching.draft = None;
                matching.notice = Some(("검토한 회로를 새 편집 개정에 적용했습니다.".to_owned(),false));
                matching.open(project);
                Some(matching.new_focus.handle())
            }
            Err(error) =>
            {
                matching.notice = Some((crate::core_display::error(&error), true));
                Some(draft.check.handle())
            }
        }
    }).flatten();
    if workspace.update_results(|view,_| !view.matching.has_draft()) == Some(true)
    {
        workspace.scroll.set_offset(Default::default());
    }
    focus(next,window,cx);
}

fn optional(value: &str) -> Value
{
    if value.is_empty()
    {
        Value::Null
    }
    else
    {
        json!(value)
    }
}

fn component(kind: &str) -> (&'static str, &'static [&'static str])
{
    match kind
    {
        "L" => ("inductance", &["nH","uH","H"]),
        "C" => ("capacitance", &["pF","nF","uF","F"]),
        _ => ("impedance", &["ohm","kohm"]),
    }
}
