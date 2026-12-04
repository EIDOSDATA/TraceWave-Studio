//! @brief 사용자가 제출한 외부 처리 단계와 고정 입출력 자료를 편집한다.

use super::{AnchoredControl, Input, array, focus, input_pair, status};
use crate::result_view::{source_button, table};
use crate::workspace::{Workspace, control, section_title};
use gpui::{App, ClickEvent, Context, Div, FocusHandle, ScrollHandle, Stateful, Window, div, prelude::*};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};

const MAX_STEPS: usize = 32;
const STEP_TAB: isize = 89;
const TEXT_FIELDS: [(&str, &str, &str); 6] = [
    ("name","measurement-processing-name","단계 이름"),
    ("tool","measurement-processing-tool","사용한 도구"),
    ("version","measurement-processing-version","도구 버전"),
    ("reference_plane_before","measurement-processing-before","처리 전 기준면"),
    ("reference_plane_after","measurement-processing-after","처리 후 기준면"),
    ("uncertainty_notes","measurement-processing-notes","불확도 기록"),
];

struct Endpoint
{
    key: &'static str,
    detail: &'static str,
    select_id: &'static str,
    select_label: &'static str,
    clear_id: &'static str,
    clear_label: &'static str,
    label: &'static str,
}

const ENDS: [Endpoint; 2] = [
    Endpoint {key:"input_anchor",detail:"measurement-processing-input",select_id:"measurement-processing-pin-input",
        select_label:"선택한 결과를 입력 자료로 고정",clear_id:"measurement-processing-clear-input",clear_label:"입력 자료 연결 해제",label:"입력 자료"},
    Endpoint {key:"output_anchor",detail:"measurement-processing-output",select_id:"measurement-processing-pin-output",
        select_label:"선택한 결과를 출력 자료로 고정",clear_id:"measurement-processing-clear-output",clear_label:"출력 자료 연결 해제",label:"출력 자료"},
];

pub(super) struct Processing
{
    original: Vec<Value>,
    rows: Vec<Value>,
    editor: Option<StepEditor>,
    scroll: ScrollHandle,
    add: AnchoredControl,
}

impl Processing
{
    pub(super) fn new(rows: &Value, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let original = array(rows).to_vec();
        Self {rows:original.clone(),original,editor:None,scroll:scroll.clone(),add:AnchoredControl::new(STEP_TAB,scroll,window,cx)}
    }

    pub(super) fn collect(&self, changes: &mut Map<String, Value>) -> Result<()>
    {
        if self.editor.is_some()
        {
            return Err(Error::Conflict("외부 처리 단계의 입력을 반영하거나 취소한 뒤 기록을 검토하십시오."));
        }
        if self.rows != self.original
        {
            let ordered: Vec<_> = self.rows.iter().enumerate().map(|(index,row)| {
                let mut row = row.clone();
                row["order"] = json!(index);
                row
            }).collect();
            changes.insert("external_processing".to_owned(),json!(ordered));
        }
        Ok(())
    }

    pub(super) fn render(&self, current_source: &Value, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let panel = div().id("measurement-processing-panel").flex().flex_col().gap_2()
            .anchor_scroll(Some(self.add.anchor.clone())).child(section_title("외부 처리 기록"));
        if let Some(editor) = &self.editor
        {
            return panel.child(editor.render(current_source,cx));
        }
        panel.child(div().flex().child(control("measurement-processing-add","외부 처리 단계 추가",STEP_TAB)
            .track_focus(&self.add.focus).on_click(cx.listener(|workspace, _, window, cx| open_step(workspace,None,window,cx)))))
            .children(self.rows.iter().enumerate().map(|(index,row)| {
                let heading = format!("{}단계 {}",index + 1,text(&row["name"]));
                div().flex().flex_wrap().gap_2()
                    .child(status(format!("measurement-processing-row-{index}"),heading.clone()))
                    .child(source_button(format!("measurement-processing-edit-{index}"),format!("{heading} 편집"),64,false)
                        .on_click(cx.listener(move |workspace, _, window, cx| open_step(workspace,Some(index),window,cx))))
                    .when(index > 0, |bar| bar.child(source_button(format!("measurement-processing-up-{index}"),
                        format!("{heading} 위로 이동"),64,false).on_click(cx.listener(move |workspace, _, _, cx| {
                        move_step(workspace,index,index - 1,cx);
                    }))))
                    .when(index + 1 < self.rows.len(), |bar| bar.child(source_button(format!("measurement-processing-down-{index}"),
                        format!("{heading} 아래로 이동"),64,false).on_click(cx.listener(move |workspace, _, _, cx| {
                        move_step(workspace,index,index + 1,cx);
                    }))))
            }))
    }
}

struct StepEditor
{
    index: Option<usize>,
    step: Value,
    fields: [Input; TEXT_FIELDS.len()],
    source: Input,
    ends: [AnchoredControl; 2],
    actions: [AnchoredControl; 3],
}

impl StepEditor
{
    fn new(index: Option<usize>, step: Value, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let fields = TEXT_FIELDS.map(|(key,id,label)| Input::new(id,label,step[key].as_str().unwrap_or_default().to_owned(),
            STEP_TAB,scroll,window,cx));
        let source = Input::new("measurement-processing-source","외부 처리 출처 추가",String::new(),STEP_TAB,scroll,window,cx);
        let ends = std::array::from_fn(|_| AnchoredControl::new(STEP_TAB,scroll,window,cx));
        let actions = std::array::from_fn(|_| AnchoredControl::new(STEP_TAB,scroll,window,cx));
        Self {index,step,fields,source,ends,actions}
    }

    fn input(&self, cx: &App) -> Result<Value>
    {
        let mut step = self.step.clone();
        if self.fields[0].value(cx)?.trim().is_empty()
        {
            return Err(Error::Schema("외부 처리 단계 이름을 입력하십시오."));
        }
        for ((key,_,_),field) in TEXT_FIELDS.iter().zip(&self.fields)
        {
            let value = field.value(cx)?;
            if value != field.initial
            {
                step[*key] = if value.trim().is_empty() {Value::Null} else {json!(value)};
            }
        }
        let source = self.source.value(cx)?;
        if !source.trim().is_empty()
        {
            let sources = step["source_refs"].as_array_mut().ok_or(Error::Integrity("외부 처리의 출처 목록이 없습니다."))?;
            if !sources.iter().any(|item| item == source)
            {
                sources.push(json!(source));
            }
        }
        Ok(step)
    }

    fn render(&self, current_source: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let [name,tool,version,before,after,uncertainty] = &self.fields;
        let [stage,discard,remove] = &self.actions;
        let mut panel = div().flex().flex_col().gap_2()
            .child(name.render()).child(input_pair(tool,version)).child(input_pair(before,after)).child(uncertainty.render())
            .child(self.source.render())
            .children(array(&self.step["source_refs"]).iter().filter_map(Value::as_str).enumerate().map(|(index,source)|
                status(format!("measurement-processing-source-{index}"),format!("기록한 출처 {source}"))));
        let anchor = pinned_anchor(current_source);
        let description = if anchor.is_some()
        {
            format!("결과 원본 목록에서 선택한 자료 {} · SHA-256 {}",text(&current_source["label"]),text(&current_source["pin"]["dataset_sha256"]))
        }
        else
        {
            "입출력에 연결할 자료를 결과 원본 목록에서 선택하십시오.".to_owned()
        };
        panel = panel.child(status("measurement-processing-current-source",description));
        for (end,focus) in ENDS.iter().zip(&self.ends)
        {
            let key = end.key;
            let recorded = &self.step[key];
            panel = panel.child(status(end.detail,format!("{} {}",end.label,anchor_text(recorded))));
            panel = panel.child(div().flex().flex_wrap().gap_2()
                .when_some(anchor.clone(), |bar, anchor| bar.child(control(end.select_id,end.select_label,STEP_TAB)
                    .track_focus(&focus.focus).anchor_scroll(Some(focus.anchor.clone()))
                    .on_click(cx.listener(move |workspace, _, _, cx| set_anchor(workspace,key,anchor.clone(),cx)))))
                .when(!recorded.is_null(), |bar| bar.child(control(end.clear_id,end.clear_label,STEP_TAB)
                    .on_click(cx.listener(move |workspace, _, _, cx| set_anchor(workspace,key,Value::Null,cx))))));
        }
        panel.child(div().flex().flex_wrap().gap_2()
            .child(control("measurement-processing-stage","외부 처리 단계 반영",STEP_TAB).track_focus(&stage.focus)
                .anchor_scroll(Some(stage.anchor.clone())).on_click(cx.listener(stage_step)))
            .child(control("measurement-processing-discard","외부 처리 입력 취소",STEP_TAB).track_focus(&discard.focus)
                .anchor_scroll(Some(discard.anchor.clone())).on_click(cx.listener(finish_step::<false>)))
            .when(self.index.is_some(), |bar| bar.child(control("measurement-processing-remove","외부 처리 단계 제거",STEP_TAB)
                .track_focus(&remove.focus).anchor_scroll(Some(remove.anchor.clone())).on_click(cx.listener(finish_step::<true>)))))
    }
}

fn open_step(workspace: &mut Workspace, index: Option<usize>, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|view, _| {
        let draft = view.measurement.editor.as_mut()?;
        let processing = &mut draft.processing;
        let step = match index
        {
            Some(index) => processing.rows.get(index)?.clone(),
            None if processing.rows.len() < MAX_STEPS => empty_step(processing.rows.len()),
            None =>
            {
                view.measurement.notice = Some((Error::Resource("외부 처리는 한 기록에 32단계까지 추가할 수 있습니다.").to_string(),true));
                return None;
            }
        };
        let editor = StepEditor::new(index,step,&processing.scroll,window,cx);
        let next = editor.fields[0].entity.read(cx).focus.clone();
        processing.add.anchor.scroll_to(window,cx);
        processing.editor = Some(editor);
        draft.review = None;
        view.measurement.notice = None;
        Some(next)
    }).flatten();
    focus(next,window,cx);
}

fn set_anchor(workspace: &mut Workspace, key: &'static str, anchor: Value, cx: &mut Context<Workspace>)
{
    workspace.edit_results(|view, _| {
        if let Some(editor) = view.measurement.editor.as_mut().and_then(|draft| draft.processing.editor.as_mut())
        {
            editor.step[key] = anchor;
            view.measurement.notice = None;
        }
    });
    cx.notify();
}

fn move_step(workspace: &mut Workspace, from: usize, to: usize, cx: &mut Context<Workspace>)
{
    workspace.edit_results(|view, _| {
        if let Some(draft) = &mut view.measurement.editor
        {
            let processing = &mut draft.processing;
            if processing.editor.is_none() && from < processing.rows.len() && to < processing.rows.len()
            {
                processing.rows.swap(from,to);
                draft.review = None;
                view.measurement.notice = None;
            }
        }
    });
    cx.notify();
}

fn stage_step(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|view, _| {
        let draft = view.measurement.editor.as_mut()?;
        let processing = &mut draft.processing;
        let editor = processing.editor.as_ref()?;
        let step = match editor.input(cx)
        {
            Ok(step) => step,
            Err(error) =>
            {
                view.measurement.notice = Some((error.to_string(),true));
                return None;
            }
        };
        if let Some(index) = editor.index
        {
            processing.rows[index] = step;
        }
        else
        {
            processing.rows.push(step);
        }
        processing.editor = None;
        draft.review = None;
        view.measurement.notice = None;
        Some(processing.add.focus.clone())
    }).flatten();
    focus(next,window,cx);
}

fn finish_step<const REMOVE: bool>(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next: Option<FocusHandle> = workspace.edit_results(|view, _| {
        let draft = view.measurement.editor.as_mut()?;
        let processing = &mut draft.processing;
        let editor = processing.editor.take()?;
        if REMOVE
        {
            processing.rows.remove(editor.index?);
            draft.review = None;
        }
        view.measurement.notice = None;
        Some(processing.add.focus.clone())
    }).flatten();
    focus(next,window,cx);
}

fn empty_step(index: usize) -> Value
{
    json!({"name":null,"tool":null,"version":null,"input_anchor":null,"output_anchor":null,"order":index,
        "reference_plane_before":null,"reference_plane_after":null,"uncertainty_notes":null,"source_refs":[]})
}

fn pinned_anchor(source: &Value) -> Option<Value>
{
    if source["source"].is_object() && source["pin"].is_object()
    {
        return Some(json!({"kind":"pinned_result","source":source["source"],"pin":source["pin"]}));
    }
    None
}

fn anchor_text(anchor: &Value) -> String
{
    match anchor["kind"].as_str()
    {
        Some("pinned_result") =>
        {
            let source = &anchor["source"];
            let hash = text(&anchor["pin"]["dataset_sha256"]);
            if source["kind"] == "solver"
            {
                return format!("해석 결과 {} · SHA-256 {hash}",text(&source["artifact_id"]));
            }
            format!("{} · 개정 {} · SHA-256 {hash}",text(&source["dataset_id"]),text(&source["revision_id"]))
        }
        Some("network_artifact") =>
            format!("등록 자료 {} · SHA-256 {}",text(&anchor["dataset_id"]),text(&anchor["dataset"]["sha256"])),
        _ => "미정".to_owned(),
    }
}

fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or("미정")
}

pub(super) fn review(candidate: &Value) -> Div
{
    render_steps("measurement-processing-review",&candidate["record"]["external_processing"])
}

pub(in crate::result_view::measurement) fn read(record: &Value) -> Div
{
    let rows = &record["record"]["external_processing"];
    if array(rows).is_empty()
    {
        return div().child(status("measurement-processing-empty","제출한 외부 처리 단계가 없습니다.".to_owned()));
    }
    render_steps("measurement-processing-table",rows)
}

fn render_steps(id: &'static str, raw: &Value) -> Div
{
    let rows = array(raw);
    let mut panel = div().flex().flex_col().gap_2();
    if rows.is_empty()
    {
        return panel;
    }
    let headings = rows.iter().enumerate().map(|(index,row)| (format!("{id}-{index}"),
        vec![(index + 1).to_string(),text(&row["name"]).to_owned(),text(&row["tool"]).to_owned(),text(&row["version"]).to_owned(),
            text(&row["reference_plane_before"]).to_owned(),text(&row["reference_plane_after"]).to_owned()])).collect();
    panel = panel.child(table(id,"외부 처리 단계", &["순서","처리","도구","버전","처리 전 기준면","처리 후 기준면"],headings));
    panel.children(rows.iter().enumerate().map(|(index,row)| {
        div().flex().flex_col().gap_1().children(ENDS.iter().map(|end|
            status(format!("{id}-{index}-{}",end.key),format!("{}단계 {} {}",index + 1,end.label,anchor_text(&row[end.key])))))
            .when_some(row["uncertainty_notes"].as_str(), |panel, notes|
                panel.child(status(format!("{id}-{index}-notes"),format!("불확도 기록 {notes}"))))
            .children(array(&row["source_refs"]).iter().filter_map(Value::as_str).enumerate().map(|(source_index,source)|
                status(format!("{id}-{index}-source-{source_index}"),format!("기록한 출처 {source}"))))
    }))
}
