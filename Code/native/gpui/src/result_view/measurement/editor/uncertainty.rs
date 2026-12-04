//! @brief 고정 자료의 행렬 대상과 범위를 지정해 불확도 행을 작성한다.

use super::{Input, Review, array, focus, input_pair, scroll_focus, status, submitted_quantity, value_and_unit};
use super::attachment::Attachments;
use crate::result_view::{source_button, table};
use crate::workspace::{Workspace, control, section_title};
use gpui::{App, ClickEvent, Context, Div, FocusHandle, ScrollAnchor, ScrollHandle, Stateful, Subscription, Window, div, prelude::*};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

const MAX_ROWS: usize = 32;
const ROW_TAB: isize = 89;
const REPRESENTATIONS: &[(&str, &str)] = &[
    ("real","실수"),("imag","허수"),("magnitude","크기"),("magnitude_db","크기 dB"),("phase_deg","위상 °"),
];
const FORMS: &[(&str, &str)] = &[
    ("unspecified","미정"),("standard","표준"),("combined_standard","합성 표준"),("expanded","확장"),
];
const SCALES: &[(&str, &str)] = &[("unspecified","미정"),("absolute","절대"),("relative","상대")];
const ESTIMATIONS: &[(&str, &str)] = &[("unspecified","미정"),("type_a","A형"),("type_b","B형")];
const CORRELATION: &[(&str, &str)] = &[
    ("unknown","미정"),("declared_independent","독립으로 명시"),("documented","문서 근거"),
];

pub(super) struct Uncertainties
{
    original: Vec<Value>,
    rows: Vec<Value>,
    editor: Option<RowEditor>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    anchor: ScrollAnchor,
    _scroll_focus: Subscription,
}

impl Uncertainties
{
    /// @brief 기존 행은 원래 제출 형식과 순서를 편집 초안에 복제한다.
    pub(super) fn new(source: &Value, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let submitted = array(submitted_quantity(source,"uncertainty"));
        let original: Vec<_> = array(&source["record"]["uncertainty"]).iter().map(|row|
            submitted.iter().find(|input| input["id"] == row["id"]).unwrap_or(row).clone()).collect();
        let handle = cx.focus_handle().tab_index(ROW_TAB).tab_stop(true);
        let anchor = ScrollAnchor::for_handle(scroll.clone());
        let subscription = scroll_focus(&handle,&anchor,window,cx);
        Self {rows:original.clone(),original,editor:None,scroll:scroll.clone(),focus:handle,anchor,_scroll_focus:subscription}
    }

    pub(super) fn collect(&self, changes: &mut Map<String, Value>) -> Result<()>
    {
        if self.editor.is_some()
        {
            return Err(Error::Conflict("불확도 행 입력을 반영하거나 취소한 뒤 기록을 검토하십시오."));
        }
        if self.rows != self.original
        {
            changes.insert("uncertainty".to_owned(),json!(self.rows));
        }
        Ok(())
    }

    pub(super) fn render(&self, descriptor: &Value, attachments: &Attachments, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let panel = div().id("measurement-uncertainty-panel").flex().flex_col().gap_2()
            .anchor_scroll(Some(self.anchor.clone())).child(section_title("측정 불확도"));
        if let Some(editor) = &self.editor
        {
            return panel.child(editor.render(attachments,cx));
        }
        let panel = panel.child(div().flex().gap_2()
            .child(control("measurement-uncertainty-add","불확도 행 추가",ROW_TAB).track_focus(&self.focus)
                .on_click(cx.listener(|workspace, _, window, cx| {
                    open_row(workspace,None,window,cx);
                }))));
        panel.children(self.rows.iter().enumerate().map(|(index,row)| {
            let target = target_text(descriptor,row);
            div().flex().flex_wrap().gap_2()
                .child(status(format!("measurement-uncertainty-row-{index}"),format!("{} · {} · {}",
                    target,choice_label(FORMS,&row["form"]),number_text(&row["value"],None))))
                .child(source_button(format!("measurement-uncertainty-edit-{index}"),format!("{target} 불확도 편집"),64,false)
                    .on_click(cx.listener(move |workspace, _, window, cx| open_row(workspace,Some(index),window,cx))))
        }))
    }
}

struct RowEditor
{
    index: Option<usize>,
    row: Value,
    value: Input,
    factor: Input,
    probability: Input,
    freedom: Input,
    repetitions: Input,
    start: Input,
    stop: Input,
    samples: Input,
    distribution: Input,
    method: Input,
    reference_source: Input,
    choices: Vec<ChoiceGroup>,
    actions: [AnchoredControl; 3],
}

impl RowEditor
{
    fn new(index: Option<usize>, row: Value, descriptor: &Value, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Self
    {
        let root = "measurement-uncertainty";
        let mut field = |key,label,text| Input::new(format!("{root}-{key}"),label,text,ROW_TAB,scroll,window,cx);
        let value = field("value","불확도 값과 단위 (1, %, ohm, S, dB, deg)",number_text(&row["value"],None));
        let factor = field("factor","포함 인자 k",scalar_text(&row["coverage_factor"]));
        let probability = field("probability","포함 확률 (0 초과 1 미만)",scalar_text(&row["coverage_probability"]));
        let freedom = field("freedom","유효 자유도",scalar_text(&row["degrees_of_freedom"]));
        let repetitions = field("repetitions","반복 횟수",scalar_text(&row["repetitions"]));
        let band = &row["scope"]["frequency_range_hz"];
        let (start,stop) = if band.is_object()
        {
            (&band["start"],&band["stop"])
        }
        else
        {
            (&band[0],&band[1])
        };
        let start = field("start","불확도 대역 시작",number_text(start,Some("Hz")));
        let stop = field("stop","불확도 대역 끝",number_text(stop,Some("Hz")));
        let samples = array(&row["scope"]["sample_indices"]).iter().map(Value::to_string).collect::<Vec<_>>().join(", ");
        let samples = field("samples","명시 표본 순번 (0부터, 쉼표 구분)",samples);
        let distribution = field("distribution","분포",row["distribution"].as_str().unwrap_or_default().to_owned());
        let method = field("method","불확도 산정 방법",row["method"].as_str().unwrap_or_default().to_owned());
        let reference_source = field("source","불확도 근거 출처 추가",String::new());
        let mut choices = Vec::new();
        for (name,label,path) in [
            ("row","수신 포트","/measurand/row_port_id"),("column","송신 포트","/measurand/column_port_id"),
        ]
        {
            let items = array(&descriptor["port_ids"]).iter().enumerate().map(|(index,id)| (id.clone(),port_text(descriptor,index)));
            choices.push(ChoiceGroup::new(name,label,path,items,scroll,window,cx));
        }
        for (name,label,path,options) in [
            ("representation","복소 자료 표현","/measurand/representation",REPRESENTATIONS),("form","불확도 분류","/form",FORMS),
            ("scale","크기 기준","/scale",SCALES),("estimation","추정 분류","/estimation",ESTIMATIONS),
            ("correlation","상관 가정","/correlation/state",CORRELATION),
        ]
        {
            let items = options.iter().map(|(value,label)| (json!(value),(*label).to_owned()));
            choices.push(ChoiceGroup::new(name,label,path,items,scroll,window,cx));
        }
        let actions = std::array::from_fn(|_| AnchoredControl::new(scroll,window,cx));
        Self {index,row,value,factor,probability,freedom,repetitions,start,stop,samples,distribution,method,reference_source,choices,actions}
    }

    /// @brief 변경한 입력을 원문 단위로 보내고 나머지 행 값은 유지한다.
    fn input(&self, cx: &App) -> Result<Value>
    {
        let mut row = self.row.clone();
        if ["/measurand/row_port_id","/measurand/column_port_id","/measurand/representation"].iter()
            .any(|path| row.pointer(path).is_none_or(Value::is_null))
        {
            return Err(Error::Schema("불확도 대상의 수신·송신 포트와 표현을 선택하십시오."));
        }
        for (key,field) in [("value",&self.value),("coverage_factor",&self.factor),("coverage_probability",&self.probability),
            ("degrees_of_freedom",&self.freedom),("repetitions",&self.repetitions),("distribution",&self.distribution),("method",&self.method)]
        {
            let value = field.value(cx)?;
            if value == field.initial
            {
                continue;
            }
            row[key] = if value.trim().is_empty()
            {
                Value::Null
            }
            else
            {
                match key
                {
                    "value" => raw_quantity(value,"불확도 값과 단위를 입력하십시오.")?,
                    "distribution" | "method" => json!(value),
                    _ => json!({"text":value,"unit":"1"}),
                }
            };
        }
        let start = self.start.value(cx)?;
        let stop = self.stop.value(cx)?;
        if start != self.start.initial || stop != self.stop.initial
        {
            row["scope"]["frequency_range_hz"] = if start.trim().is_empty() && stop.trim().is_empty()
            {
                Value::Null
            }
            else
            {
                let message = "불확도 대역의 양 끝을 값과 단위로 입력하십시오.";
                json!({"start":raw_quantity(start,message)?,"stop":raw_quantity(stop,message)?})
            };
        }
        let samples = self.samples.value(cx)?;
        if samples != self.samples.initial
        {
            row["scope"]["sample_indices"] = if samples.trim().is_empty()
            {
                Value::Null
            }
            else
            {
                let indexes = samples.split(',').map(|item| item.trim().parse::<u64>()
                    .map_err(|_| Error::Schema("표본 순번을 쉼표로 구분한 0 이상의 정수로 입력하십시오.")))
                    .collect::<Result<Vec<_>>>()?;
                json!(indexes)
            };
        }
        let source = self.reference_source.value(cx)?;
        if !source.trim().is_empty()
        {
            let sources = row["source_refs"].as_array_mut().ok_or(Error::Integrity("불확도 근거 출처 목록이 없습니다."))?;
            if !sources.iter().any(|item| item == source)
            {
                sources.push(json!(source));
            }
        }
        Ok(row)
    }

    fn render(&self, attachments: &Attachments, cx: &mut Context<Workspace>) -> Div
    {
        let [stage, discard, remove] = &self.actions;
        div().flex().flex_col().gap_2()
            .child(input_pair(&self.value,&self.factor))
            .child(input_pair(&self.probability,&self.freedom))
            .child(input_pair(&self.repetitions,&self.distribution))
            .child(self.method.render())
            .child(input_pair(&self.start,&self.stop))
            .child(self.samples.render())
            .children(self.choices.iter().map(|group| group.render(&self.row,cx)))
            .child(self.references(attachments,cx))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("measurement-uncertainty-stage","불확도 행 반영",ROW_TAB).track_focus(&stage.focus)
                    .anchor_scroll(Some(stage.anchor.clone())).on_click(cx.listener(stage_row)))
                .child(control("measurement-uncertainty-discard","불확도 행 입력 취소",ROW_TAB).track_focus(&discard.focus)
                    .anchor_scroll(Some(discard.anchor.clone())).on_click(cx.listener(finish_row::<false>)))
                .when(self.index.is_some(), |bar| bar.child(control("measurement-uncertainty-remove","불확도 행 제거",ROW_TAB)
                    .track_focus(&remove.focus).anchor_scroll(Some(remove.anchor.clone())).on_click(cx.listener(finish_row::<true>)))))
    }

    fn references(&self, attachments: &Attachments, cx: &mut Context<Workspace>) -> Div
    {
        let mut available = attachments.record_attachments().peekable();
        let reference = &self.row["correlation"]["reference"];
        let mut panel = div().flex().flex_col().gap_2()
            .child(status("measurement-uncertainty-reference",reference_text(reference,attachments.record_attachments())))
            .child(self.reference_source.render())
            .children(array(&self.row["source_refs"]).iter().filter_map(Value::as_str).enumerate().map(|(index,source)|
                status(format!("measurement-uncertainty-source-{index}"),format!("기록한 출처 {source}"))));
        if available.peek().is_none()
        {
            panel = panel.child(status("measurement-uncertainty-reference-empty","근거로 연결할 첨부를 위에서 등록하거나 선택하십시오.".to_owned()));
        }
        panel = panel.child(div().flex().flex_wrap().gap_2().children(available.enumerate().map(|(index,item)| {
            let title = item["name"].as_str().unwrap_or("등록 첨부");
            let artifact = item["artifact"].clone();
            source_button(format!("measurement-uncertainty-reference-{index}"),format!("{title} · 상관 근거 선택"),64,*reference == artifact)
                .on_click(cx.listener(move |workspace, _, _, cx| select_reference(workspace,artifact.clone(),cx)))
        })));
        panel.when(!reference.is_null(),|panel| panel.child(div().flex()
            .child(control("measurement-uncertainty-clear-reference","상관 근거 연결 해제",ROW_TAB)
                .on_click(cx.listener(|workspace, _, _, cx| select_reference(workspace,Value::Null,cx))))))
    }
}

struct AnchoredControl
{
    focus: FocusHandle,
    anchor: ScrollAnchor,
    _scroll_focus: Subscription,
}

impl AnchoredControl
{
    fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let focus = cx.focus_handle().tab_index(ROW_TAB).tab_stop(true);
        let anchor = ScrollAnchor::for_handle(scroll.clone());
        let subscription = scroll_focus(&focus,&anchor,window,cx);
        Self {focus,anchor,_scroll_focus:subscription}
    }
}

struct ChoiceGroup
{
    name: &'static str,
    label: &'static str,
    path: &'static str,
    options: Vec<(Value, String, AnchoredControl)>,
}

impl ChoiceGroup
{
    fn new(name: &'static str, label: &'static str, path: &'static str, options: impl Iterator<Item = (Value,String)>,
        scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let options = options.map(|(value,title)| (value,title,AnchoredControl::new(scroll,window,cx))).collect();
        Self {name,label,path,options}
    }

    fn render(&self, row: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let path = self.path;
        let buttons = self.options.iter().enumerate().map(|(index,(value,title,control))| {
            let selected = row.pointer(path) == Some(value);
            let value = value.clone();
            let button = source_button(format!("measurement-uncertainty-{}-{index}",self.name),format!("{} · {title}",self.label),64,selected)
                .track_focus(&control.focus).anchor_scroll(Some(control.anchor.clone()));
            button.on_click(cx.listener(move |workspace, _, _, cx| {
                workspace.edit_results(|view, _| {
                    if let Some(editor) = view.measurement.editor.as_mut().and_then(|draft| draft.uncertainty.editor.as_mut())
                    {
                        if let Some(field) = editor.row.pointer_mut(path)
                        {
                            *field = value.clone();
                        }
                    }
                });
                cx.notify();
            }))
        });
        div().flex().flex_col().gap_1().child(self.label).child(div().flex().flex_wrap().gap_2().children(buttons))
    }
}

fn open_row(workspace: &mut Workspace, index: Option<usize>, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|view, _| {
        let draft = view.measurement.editor.as_mut()?;
        let uncertainty = &mut draft.uncertainty;
        let row = match index
        {
            Some(index) => uncertainty.rows.get(index)?.clone(),
            None if uncertainty.rows.len() < MAX_ROWS => empty_row(&draft.source["descriptor"]["parameter_kind"]),
            None =>
            {
                view.measurement.notice = Some((Error::Resource("불확도는 한 기록에 32개까지 추가할 수 있습니다.").to_string(),true));
                return None;
            }
        };
        let editor = RowEditor::new(index,row,&draft.source["descriptor"],&uncertainty.scroll,window,cx);
        let next = editor.value.entity.read(cx).focus.clone();
        uncertainty.anchor.scroll_to(window,cx);
        uncertainty.editor = Some(editor);
        draft.review = None;
        view.measurement.notice = None;
        Some(next)
    }).flatten();
    focus(next,window,cx);
}

fn select_reference(workspace: &mut Workspace, reference: Value, cx: &mut Context<Workspace>)
{
    workspace.edit_results(|view, _| {
        if let Some(draft) = &mut view.measurement.editor
        {
            if reference.is_null() || draft.attachments.record_attachments().any(|item| item["artifact"] == reference)
            {
                if let Some(editor) = &mut draft.uncertainty.editor
                {
                    editor.row["correlation"]["reference"] = reference;
                    view.measurement.notice = None;
                }
            }
        }
    });
    cx.notify();
}

fn stage_row(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|view, _| {
        let draft = view.measurement.editor.as_mut()?;
        let uncertainty = &mut draft.uncertainty;
        let editor = uncertainty.editor.as_ref()?;
        let input = match editor.input(cx)
        {
            Ok(input) => input,
            Err(error) =>
            {
                view.measurement.notice = Some((error.to_string(),true));
                return None;
            }
        };
        if let Some(index) = editor.index
        {
            uncertainty.rows[index] = input;
        }
        else
        {
            uncertainty.rows.push(input);
        }
        uncertainty.editor = None;
        draft.review = None;
        view.measurement.notice = None;
        Some(uncertainty.focus.clone())
    }).flatten();
    focus(next,window,cx);
}

fn finish_row<const REMOVE: bool>(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|view, _| {
        let draft = view.measurement.editor.as_mut()?;
        let uncertainty = &mut draft.uncertainty;
        let editor = uncertainty.editor.take()?;
        if REMOVE
        {
            uncertainty.rows.remove(editor.index?);
            draft.review = None;
        }
        view.measurement.notice = None;
        Some(uncertainty.focus.clone())
    }).flatten();
    focus(next,window,cx);
}

fn empty_row(kind: &Value) -> Value
{
    json!({"id":Uuid::new_v4(),"measurand":{"parameter_kind":kind,"row_port_id":null,"column_port_id":null,"representation":null},
        "scope":{"frequency_range_hz":null,"sample_indices":null},"form":"unspecified","scale":"unspecified","value":null,
        "coverage_factor":null,"coverage_probability":null,"distribution":null,"estimation":"unspecified","degrees_of_freedom":null,
        "correlation":{"state":"unknown","reference":null},"method":null,"repetitions":null,"source_refs":[]})
}

fn raw_quantity(value: &str, message: &'static str) -> Result<Value>
{
    let (text,unit) = value_and_unit(value,message)?;
    Ok(json!({"text":text,"unit":unit}))
}

fn scalar_text(value: &Value) -> String
{
    value["text"].as_str().map(str::to_owned).or_else(|| value.as_number().map(ToString::to_string)).unwrap_or_default()
}

fn number_text(value: &Value, default_unit: Option<&str>) -> String
{
    if let Some(unit) = value["unit"].as_str()
    {
        let text = value["text"].as_str().map_or_else(|| value["number"].to_string(),str::to_owned);
        return format!("{text} {unit}");
    }
    if let (Some(number),Some(unit)) = (value.as_number(),default_unit)
    {
        return format!("{number} {unit}");
    }
    String::new()
}

fn choice_label<'a>(choices: &'a [(&str, &str)], value: &Value) -> &'a str
{
    choices.iter().find(|(key,_)| value == *key).map_or("미정",|(_,label)| label)
}

fn port_text(descriptor: &Value, index: usize) -> String
{
    let number = index + 1;
    descriptor["port_names"][index].as_str().map_or_else(|| format!("{number}번"),|name| format!("{number}번 {name}"))
}

fn target_text(descriptor: &Value, row: &Value) -> String
{
    let target = &row["measurand"];
    let port = |key| array(&descriptor["port_ids"]).iter().position(|id| *id == target[key])
        .map_or_else(|| "미정".to_owned(),|index| port_text(descriptor,index));
    format!("{} 수신 {} · 송신 {} · {}",target["parameter_kind"].as_str().unwrap_or("미정"),
        port("row_port_id"),port("column_port_id"),choice_label(REPRESENTATIONS,&target["representation"]))
}

fn scope_text(row: &Value, raw: Option<&Value>) -> String
{
    let scope = &row["scope"];
    let range = &scope["frequency_range_hz"];
    let submitted = raw.map(|input| &input["scope"]["frequency_range_hz"]).filter(|value| value.is_object());
    let mut display = Vec::new();
    if let Some(submitted) = submitted
    {
        display.push(format!("{}–{}",number_text(&submitted["start"],Some("Hz")),number_text(&submitted["stop"],Some("Hz"))));
    }
    else if !range.is_null()
    {
        display.push(format!("{}–{}",number_text(&range[0],Some("Hz")),number_text(&range[1],Some("Hz"))));
    }
    let samples = array(&scope["sample_indices"]);
    if !samples.is_empty()
    {
        let listed = samples.iter().take(6).map(Value::to_string).collect::<Vec<_>>().join(", ");
        let suffix = if samples.len() > 6 {format!(" 외 {}개",samples.len()-6)} else {String::new()};
        display.push(format!("표본 {listed}{suffix}"));
    }
    if display.is_empty()
    {
        "미정".to_owned()
    }
    else
    {
        display.join(" · ")
    }
}

fn reference_text<'a>(reference: &Value, mut attachments: impl Iterator<Item = &'a Value>) -> String
{
    let Some(hash) = reference["sha256"].as_str() else
    {
        return "상관 근거 첨부 미정".to_owned();
    };
    let name = attachments.find(|item| item["artifact"] == *reference)
        .and_then(|item| item["name"].as_str()).unwrap_or("등록 첨부");
    format!("상관 근거 {name} · SHA-256 {hash}")
}

fn evidence_table(id: &str, record: &Value) -> Div
{
    let attachments = array(&record["attachments"]);
    div().flex().flex_col().gap_1().children(array(&record["uncertainty"]).iter().enumerate().map(|(index,row)| {
        let correlation = &row["correlation"];
        let state = choice_label(CORRELATION,&correlation["state"]);
        let details = reference_text(&correlation["reference"],attachments.iter());
        div().flex().flex_col().gap_1()
            .child(status(format!("{id}-evidence-{index}"),format!("불확도 행 {} · 상관 가정 {state} · {details}",index + 1)))
            .children(array(&row["source_refs"]).iter().filter_map(Value::as_str).enumerate().map(|(source_index,source)|
                status(format!("{id}-evidence-{index}-{source_index}"),format!("기록한 출처 {source}"))))
    }))
}

pub(super) fn review(source: &Value, review: &Review) -> Div
{
    let record = &review.candidate["record"];
    let origin = review.input["parameters"]["changes"]["quantities"].get("uncertainty")
        .unwrap_or_else(|| submitted_quantity(source,"uncertainty"));
    let diagnostics = array(&review.candidate["context_assessment"]["diagnostics"]);
    div().flex().flex_col().gap_1()
        .child(rows_table("measurement-uncertainty-review",&source["descriptor"],&record["uncertainty"],origin))
        .child(evidence_table("measurement-uncertainty-review",record))
        .children(diagnostics.iter().enumerate().filter_map(|(index,item)| {
            let path = item["field_path"].as_str()?;
            let message = item["message"].as_str()?;
            (path == "uncertainty" || path.starts_with("uncertainty."))
                .then(|| status(format!("measurement-uncertainty-diagnostic-{index}"),message.to_owned()))
        }))
}

pub(in crate::result_view::measurement) fn read(record: &Value) -> Div
{
    let rows = &record["record"]["uncertainty"];
    if array(rows).is_empty()
    {
        return div().child(status("measurement-uncertainty-empty","제출한 불확도 기록이 없습니다.".to_owned()));
    }
    div().flex().flex_col().gap_1()
        .child(rows_table("measurement-uncertainty-table",&record["descriptor"],rows,submitted_quantity(record,"uncertainty")))
        .child(evidence_table("measurement-uncertainty-table",&record["record"]))
}

fn rows_table(id: &'static str, descriptor: &Value, record: &Value, origin: &Value) -> Div
{
    let rows = array(record);
    let submissions = array(origin);
    let entries = rows.iter().enumerate().map(|(index,row)| {
        let raw = submissions.iter().find(|input| input["id"] == row["id"]);
        let value = number_text(&row["value"],None);
        let submitted = raw.map_or_else(String::new,|item| number_text(&item["value"],None));
        let scalar = |key| {
            let normalized = scalar_text(&row[key]);
            if let Some(input) = raw.and_then(|item| item[key]["text"].as_str()).filter(|text| *text != normalized)
            {
                format!("{normalized} · 입력 {input}")
            }
            else
            {
                normalized
            }
        };
        let label = format!("{id}-{index}");
        (label,vec![target_text(descriptor,row),choice_label(FORMS,&row["form"]).to_owned(),
            if value.is_empty() {"미정".to_owned()} else {value},if submitted.is_empty() {"—".to_owned()} else {submitted},
            scope_text(row,raw),scalar("coverage_factor"),scalar("coverage_probability")])
    }).collect();
    div().when(!rows.is_empty(),|panel| panel.child(table(id,"측정 불확도 표",
        &["대상","분류","기록 값","원래 입력","범위","포함 인자","포함 확률"],entries)))
}
