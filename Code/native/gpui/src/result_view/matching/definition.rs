//! @brief 외부 회로 정의의 사용자 초안과 검토·적용 수명을 관리한다.

use gpui::{App, ClickEvent, Context, Div, ScrollHandle, Window, div, prelude::*};
use serde_json::{Value, json};
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

use super::{array, connection_name, source_button, state_name, status, summary};
use crate::result_view::measurement::editor::{AnchoredControl, Input, Review, focus, reveal_focus};
use crate::result_view::{action, action_with_focus};
use crate::workspace::{Workspace, control, section_title};

const ELEMENT_LIMIT: usize = 16;
const CONNECTIONS: &[&str] = &["series", "shunt"];
const STATES: &[&str] = &["connected", "open", "short", "dnp"];

pub(super) struct Draft
{
    revision: Uuid,
    command: Uuid,
    original: Value,
    title: Input,
    definition_name: Input,
    input_plane: Input,
    load_plane: Input,
    elements: Vec<Element>,
    next_position: usize,
    check: AnchoredControl,
    apply: AnchoredControl,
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
}

impl Draft
{
    pub(super) fn entry_focus(&self, cx: &App) -> gpui::FocusHandle
    {
        self.title.handle(cx)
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
        Self {revision:project.head(), command:Uuid::new_v4(), original, title,definition_name,input_plane,load_plane,elements,
            next_position,check:AnchoredControl::new(9000,scroll,window,cx),apply:AnchoredControl::new(9001,scroll,window,cx),review:None}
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
        original["name"] = json!(if definition_name.is_empty() { name } else { definition_name });
        original["input_reference_plane"] = optional(self.input_plane.value(cx)?);
        original["load_reference_plane"] = optional(self.load_plane.value(cx)?);
        original["elements"] = json!(self.elements.iter().map(|row| row.request(cx)).collect::<Result<Vec<_>>>()?);
        Ok(json!({"expected_revision":self.revision,"operation":"circuit_save","parameters":{"name":name,"definition":original}}))
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        div().flex().flex_col().gap_3().child(section_title("회로 구성"))
            .child(div().flex().gap_2().child(self.title.render()).child(self.definition_name.render()))
            .child(div().flex().gap_2().child(self.input_plane.render()).child(self.load_plane.render()))
            .when(self.elements.len() < ELEMENT_LIMIT, |panel| panel.child(div().flex().flex_wrap().gap_2()
                .children([("matching-add-r","저항 추가","R"),("matching-add-l","인덕터 추가","L"),
                    ("matching-add-c","커패시터 추가","C")].into_iter().enumerate().map(|(index,(id,label,kind))| {
                        control(id,label,60 + index as isize)
                            .on_click(cx.listener(move |workspace, _, window, cx| add(workspace,kind,window,cx)))
                    }))))
            .children(self.elements.iter().enumerate().map(|(index,element)| element.render(index,cx)))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("matching-review","회로 정의 검토",9000).track_focus(&self.check.focus)
                    .anchor_scroll(Some(self.check.anchor.clone())).on_click(cx.listener(review)))
                .when(self.review.as_ref().is_some_and(|review| review.candidate["can_apply"] == true), |line| line.child(
                    control("matching-apply","검토한 회로 적용",9001).track_focus(&self.apply.focus)
                        .anchor_scroll(Some(self.apply.anchor.clone())).on_click(cx.listener(apply)),
                ))
                .child(control("matching-cancel","회로 작성 취소",9002).on_click(action_with_focus(cx, |view, _| {
                    view.matching.draft = None;
                    view.matching.notice = None;
                    Some(view.matching.new_focus.handle())
                }))))
            .when_some(self.review.as_ref().filter(|review| review.candidate["can_apply"] == true), |panel, review| {
                panel.child(section_title("회로 정의 후보")).child(summary(&review.candidate["circuit_display"]))
            })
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
        Self {original,position,name,value,displayed,initial_text:text.to_owned()}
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

    fn render(&self, index: usize, cx: &mut Context<Workspace>) -> Div
    {
        let position = self.position;
        let ordinal = position + 1;
        let base = 75 + 16 * position;
        let kind = self.original["kind"].as_str().unwrap_or_default();
        let units = component(kind).1;
        let toggles = |field: &'static str, keys: &'static [&'static str], offset: usize,
            name: fn(&str) -> &str, cx: &mut Context<Workspace>| {
            keys.iter().enumerate().map(|(i,&choice)| {
                source_button(format!("matching-element-{position}-{field}-{choice}"),name(choice).to_owned(),base + offset + i,
                    self.original[field] == choice).aria_label(format!("{ordinal}번 소자 {}", name(choice)))
                    .on_click(action(cx, move |view, _| {
                        if let Some(row) = view.matching.draft.as_mut().and_then(|draft| draft.elements.get_mut(index))
                        {
                            row.original[field] = json!(choice);
                        }
                    }))
            }).collect::<Vec<_>>()
        };
        let name = format!("{ordinal}번 · {kind}");
        div().flex().flex_col().gap_2()
            .child(status(format!("matching-element-{position}"),name))
            .child(div().flex().gap_2().child(self.name.render()).child(self.value.render()))
            .child(div().flex().flex_wrap().gap_2()
                .children(units.iter().enumerate().map(|(i,&unit)| {
                    source_button(format!("matching-element-{position}-unit-{unit}"),unit.to_owned(),base+2+i,
                        self.displayed["display_unit"] == unit).aria_label(format!("{ordinal}번 소자 단위 {unit}"))
                        .on_click(cx.listener(move |workspace, _, window, cx| {
                            change_unit(workspace,index,unit,window,cx);
                        }))
                }))
                .children(toggles("connection",CONNECTIONS,6,connection_name,cx))
                .children(toggles("state",STATES,8,state_name,cx))
                .child(source_button(format!("matching-element-{position}-remove"),"소자 삭제".to_owned(),base+12,false)
                    .aria_label(format!("{ordinal}번 소자 삭제"))
                    .on_click(action_with_focus(cx, move |view, _| {
                        let draft = view.matching.draft.as_mut()?;
                        draft.elements.remove(index);
                        Some(draft.check.focus.clone())
                    }))))
    }
}

pub(super) fn begin(workspace: &mut Workspace, copy: bool, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.update_results(|view, project| {
        let matching = &mut view.matching;
        if matching.draft.is_some()
        {
            return None;
        }
        let template = if copy {Some(matching.selected()?)} else {None};
        let draft = Draft::open(template,project,&scroll,window,cx);
        let handle = draft.title.handle(cx);
        reveal_focus(handle.clone(),draft.title.anchor.clone(),window,cx);
        matching.draft = Some(draft);
        matching.notice = None;
        Some(handle)
    }).flatten();
    focus(next,window,cx);
}

fn add(workspace: &mut Workspace, kind: &'static str, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.update_results(|view, _| {
        let draft = view.matching.draft.as_mut()?;
        if draft.elements.len() >= ELEMENT_LIMIT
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
        draft.elements.push(form);
        Some(handle)
    }).flatten();
    focus(next,window,cx);
}

fn change_unit(workspace: &mut Workspace, index: usize, unit: &'static str, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.update_results(|view, project| {
        let matching = &mut view.matching;
        let draft = matching.draft.as_mut()?;
        let row = draft.elements.get_mut(index)?;
        let converted = row.quantity(cx).and_then(|original| {
            project.network_quantity(&json!({"expected_revision":draft.revision,"quantity":original,"display_unit":unit}))
        });
        match converted
        {
            Ok(value) =>
            {
                let position = row.position;
                let text = value["text"].as_str().unwrap_or_default().to_owned();
                row.value = Input::new(format!("matching-element-{position}-value"),format!("{}번 소자 값", position+1),
                    text.clone(),101 + 16 * position as isize,&scroll,window,cx);
                row.displayed = value["quantity"].clone();
                row.initial_text = text;
                matching.notice = None;
                let handle = row.value.handle(cx);
                reveal_focus(handle.clone(),row.value.anchor.clone(),window,cx);
                Some(handle)
            }
            Err(error) =>
            {
                matching.notice = Some((error.to_string(),true));
                None
            }
        }
    }).flatten();
    focus(next,window,cx);
}

fn review(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view, project| {
        let matching = &mut view.matching;
        let draft = matching.draft.as_mut()?;
        draft.review = None;
        matching.notice = None;
        let outcome = draft.request(cx).and_then(|input| {
            let candidate = project.preview_network_edit(&input)?;
            if candidate["can_apply"] != true
            {
                let problem = &candidate["issues"][0];
                let code = problem["code"].as_str().unwrap_or("E_SCHEMA");
                let message = problem["message"].as_str().unwrap_or("회로 정의를 검토할 수 없습니다.");
                matching.notice = Some((format!("{code} {message}"),true));
                return Ok(None);
            }
            draft.review = Some(Review {input,candidate});
            Ok(Some(draft.apply.focus.clone()))
        });
        match outcome
        {
            Ok(Some(handle)) =>
            {
                reveal_focus(handle.clone(),draft.apply.anchor.clone(),window,cx);
                Some(handle)
            }
            Ok(None) => None,
            Err(error) =>
            {
                matching.notice = Some((error.to_string(),true));
                None
            }
        }
    }).flatten();
    focus(next,window,cx);
}

fn apply(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|view, project| {
        let matching = &mut view.matching;
        let draft = matching.draft.as_mut()?;
        let reviewed = draft.review.take()?;
        let published = draft.request(cx).and_then(|input| {
            if input != reviewed.input
            {
                return Err(Error::Conflict("검토 후 회로 입력이 바뀌었습니다. 다시 검토하십시오."));
            }
            let hash = reviewed.candidate["review_hash"].as_str().ok_or(Error::Conflict("적용할 회로 검토 해시가 없습니다."))?;
            project.apply_circuit_definition_review(&input,hash,draft.command)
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
                matching.notice = Some((error.to_string(),true));
                let handle = draft.check.focus.clone();
                reveal_focus(handle.clone(),draft.check.anchor.clone(),window,cx);
                Some(handle)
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
    if value.is_empty() { Value::Null } else { json!(value) }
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
