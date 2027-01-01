//! @brief 고정 결과의 시료·교정 입력과 같은 후보의 검토 및 적용을 다룬다.

use super::{MeasurementView, array, status, submitted_quantity};
use crate::note::Note;
use crate::result_view::{Scope, Tab, import::Draft as ImportDraft};
use crate::workspace::{Workspace, control, scroll_focus, section_title};
use gpui::{App, Context, Div, Entity, FocusHandle, Role, ScrollAnchor, ScrollHandle, SharedString, Stateful, Subscription, Window,
    div, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

mod attachment;
mod planes;
mod registration;
mod range;
mod recheck;
mod resume;
mod section_review;
mod sidebar;
pub(super) mod processing;
mod quantity_edit;
pub(super) mod uncertainty;

const TEXT_FIELDS: &[(&str, &str, &str, &str)] = &[
    ("measurement-specimen-input","시료 식별","specimen","identifier"),
    ("measurement-fabrication-input","제작 개정","specimen","fabrication_revision"),
    ("measurement-assembly-input","조립 개정","specimen","assembly_revision"),
    ("measurement-measured-input","측정 일시","acquisition","measured_at"),
    ("measurement-calibration-input","교정 방식","calibration","method"),
    ("measurement-mounting-input","케이블·지그·급전 실장","fixture","mounting_notes"),
    ("measurement-pose-input","측정 환경과 자세","environment","pose"),
];
const CLASSIFICATIONS: &[(&str, &str, &str)] = &[
    ("measurement-class-unknown","분류 미정","unknown"),
    ("measurement-class-synthetic","합성 검증 자료","synthetic_fixture"),
    ("measurement-class-submitted","사용자 제출 측정","measurement"),
];
const EVIDENCE: &[(&str, &str, &str)] = &[
    ("measurement-evidence-declared","명시","declared"),
    ("measurement-evidence-planned","계획","planned"),
    ("measurement-evidence-reported","제출 근거","reported"),
];

pub(in crate::result_view) struct Input
{
    id: SharedString,
    entity: Entity<Note>,
    initial: String,
    pub(in crate::result_view) anchor: ScrollAnchor,
    _scroll_focus: Subscription,
}

impl Input
{
    pub(in crate::result_view) fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, value: String, tab: isize, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Self
    {
        let id = id.into();
        let initial = value.clone();
        let entity = cx.new(|cx| {
            let mut note = Note::new(id.clone(), label, cx).with_value(value);
            note.focus = note.focus.tab_index(tab);
            note
        });
        let anchor = ScrollAnchor::for_handle(scroll.clone());
        let focus = entity.read(cx).focus.clone();
        let subscription = scroll_focus(&focus,&anchor,window,cx);
        Self {id,entity,initial,anchor,_scroll_focus:subscription}
    }

    pub(in crate::result_view) fn value<'a>(&self, cx: &'a App) -> Result<&'a str>
    {
        self.entity.read(cx).committed_value().ok_or(Error::Conflict("한글 입력 조합을 마친 뒤 검토하십시오."))
    }

    pub(in crate::result_view) fn handle(&self, cx: &App) -> FocusHandle
    {
        self.entity.read(cx).focus.clone()
    }

    /// @brief 조합이 끝난 입력만 선택하고 오류문과 입력이 함께 보이도록 다음 배치에서 스크롤한다.
    pub(in crate::result_view) fn select_for_correction(
        &self, window: &mut Window, cx: &mut Context<Workspace>,
    ) -> Option<FocusHandle>
    {
        self.value(cx).ok()?;
        self.entity.update(cx, |note, cx| note.select_for_correction(window, cx));
        let handle = self.handle(cx);
        reveal_focus(handle.clone(), self.anchor.clone(), window, cx);
        Some(handle)
    }

    /// @brief 입력값이 바뀔 때 이 입력을 사용하는 상위 검토 화면에 변경을 전달한다.
    pub(in crate::result_view) fn observe_change(&self, cx: &mut Context<Workspace>,
        listener: impl Fn(&mut Workspace, &mut Context<Workspace>) + 'static) -> Subscription
    {
        cx.observe(&self.entity, move |workspace,_,cx| listener(workspace,cx))
    }

    pub(in crate::result_view) fn render(&self) -> Stateful<Div>
    {
        div().id(format!("{}-anchor",self.id)).min_w_0().flex_1()
            .anchor_scroll(Some(self.anchor.clone())).child(self.entity.clone())
    }
}

pub(in crate::result_view) struct AnchoredControl
{
    pub(in crate::result_view) focus: FocusHandle,
    pub(in crate::result_view) anchor: ScrollAnchor,
    _scroll_focus: Subscription,
}

impl AnchoredControl
{
    pub(in crate::result_view) fn new(tab: isize, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let focus = cx.focus_handle().tab_index(tab).tab_stop(true);
        let anchor = ScrollAnchor::for_handle(scroll.clone());
        let subscription = scroll_focus(&focus,&anchor,window,cx);
        Self {focus,anchor,_scroll_focus:subscription}
    }
}

pub(in crate::result_view) struct Review
{
    pub(in crate::result_view) input: Value,
    pub(in crate::result_view) candidate: Value,
}

pub(super) struct Draft
{
    source: Value,
    import: Option<ImportDraft>,
    previous_record: Value,
    revision: Uuid,
    stamp: String,
    command: Uuid,
    name: Input,
    reason: Input,
    text_inputs: Vec<Input>,
    averages: Input,
    start: Input,
    stop: Input,
    range_error: Option<range::Endpoint>,
    quantities: quantity_edit::Quantities,
    classification: String,
    original_classification: String,
    evidence: &'static str,
    calibration_ports: planes::CalibrationPorts,
    attachments: attachment::Attachments,
    uncertainty: uncertainty::Uncertainties,
    processing: processing::Processing,
    review: Option<Review>,
    review_id: Option<Uuid>,
    input_watches: Vec<Subscription>,
    registration_start: AnchoredControl,
    resume_focus: FocusHandle,
    page_id: Uuid,
    review_focus: FocusHandle,
    apply_focus: FocusHandle,
    actions_anchor: ScrollAnchor,
    _actions_scroll: [Subscription; 2],
}

impl Draft
{
    pub(super) fn is_import(&self) -> bool
    {
        self.import.is_some()
    }

    fn open(view: &MeasurementView, source: &Value, previous_record: Value, project: &Project, scroll: &ScrollHandle,
        window: &mut Window, cx: &mut Context<Workspace>) -> Result<Self>
    {
        let stamp = view.page["form"]["draft_time_utc"].as_str().ok_or(Error::Integrity("측정 기록 초안의 작성 시각이 없습니다."))?;
        let record = &source["record"];
        let original_classification = record["data_class"].as_str().unwrap_or("unknown").to_owned();
        let mut field = |id: &'static str,label: &'static str,value,tab| Input::new(id,label,value,tab,scroll,window,cx);
        let name = field("measurement-name-input","기록 이름",original_text(&record["name"]),70);
        let reason = field("measurement-reason-input","변경 이유",String::new(),71);
        let text_inputs = TEXT_FIELDS.iter().enumerate().map(|(index,(id,label,group,key))|
            field(id,label,original_text(&record[*group][*key]["value"]),72 + index as isize)).collect();
        let averages = &record["acquisition"]["averages"]["value"];
        let averages = averages.as_u64().map_or_else(String::new, |value| {
            submitted_quantity(source,"acquisition.averages")["text"].as_str().map_or_else(|| value.to_string(),str::to_owned)
        });
        let averages = field("measurement-averages-input","평균 횟수",averages,79);
        let range = &record["calibration"]["frequency_range_hz"]["value"];
        let submitted = submitted_quantity(source,"calibration.frequency_range_hz");
        let point = |index, key| {
            if let (Some(text),Some(unit)) = (submitted[key]["text"].as_str(),submitted[key]["unit"].as_str())
            {
                return format!("{text} {unit}");
            }
            range.as_array().and_then(|values| values.get(index)).and_then(Value::as_f64)
                .map_or_else(String::new,|value| format!("{value} Hz"))
        };
        let start = field("measurement-range-start","교정 대역 시작",point(0,"start"),80);
        let stop = field("measurement-range-stop","교정 대역 끝",point(1,"stop"),81);
        let quantities = quantity_edit::Quantities::new(source,scroll,window,cx);
        let revision = project.head();
        let calibration_ports = planes::CalibrationPorts::new(&source["descriptor"],&record["calibration"],
            &project.read_revision(revision)?,scroll,window,cx);
        let uncertainty = uncertainty::Uncertainties::new(source,scroll,window,cx);
        let processing = processing::Processing::new(&record["external_processing"],scroll,window,cx);
        let review_focus = cx.focus_handle().tab_index(90).tab_stop(true);
        let apply_focus = cx.focus_handle().tab_index(91).tab_stop(true);
        let actions_anchor = ScrollAnchor::for_handle(scroll.clone());
        let actions_scroll = [scroll_focus(&review_focus,&actions_anchor,window,cx),scroll_focus(&apply_focus,&actions_anchor,window,cx)];
        let mut draft = Self
        {
            source: source.clone(), import: None, previous_record, revision, stamp: stamp.to_owned(), command: Uuid::new_v4(), name,reason,
            text_inputs,averages,start,stop,range_error: None,quantities,classification:original_classification.clone(),original_classification,evidence:"declared",calibration_ports,
            attachments:attachment::Attachments::new(&view.page["attachments"],&record["attachments"],scroll,window,cx),
            uncertainty,processing,
            registration_start: AnchoredControl::new(66, scroll, window, cx),
            resume_focus: cx.focus_handle().tab_index(45).tab_stop(true),
            page_id: Uuid::new_v4(),
            review: None, review_id: None, input_watches: Vec::new(),
            review_focus, apply_focus, actions_anchor, _actions_scroll: actions_scroll,
        };
        draft.watch_inputs(cx);
        Ok(draft)
    }

    fn input(&self, cx: &App) -> Result<Value>
    {
        let mut values = serde_json::Map::new();
        let mut quantities = serde_json::Map::new();
        for ((_, _, group, key), field) in TEXT_FIELDS.iter().zip(&self.text_inputs)
        {
            let value = field.value(cx)?;
            if value != field.initial
            {
                let leaf = if value.trim().is_empty()
                {
                    Value::Null
                }
                else
                {
                    json!({"value":value,"evidence":self.evidence,"source_refs":[]})
                };
                values.insert(format!("{group}.{key}"), leaf);
            }
        }
        let averages = self.averages.value(cx)?;
        if averages != self.averages.initial
        {
            quantities.insert("acquisition.averages".to_owned(), if averages.trim().is_empty()
            {
                Value::Null
            }
            else
            {
                json!({"text":averages,"unit":"1","evidence":self.evidence,"source_refs":[]})
            });
        }
        let start = self.start.value(cx)?;
        let stop = self.stop.value(cx)?;
        if start != self.start.initial || stop != self.stop.initial
        {
            let range = range::input(start, stop, self.evidence)?;
            quantities.insert("calibration.frequency_range_hz".to_owned(),range);
        }
        if self.classification != self.original_classification
        {
            values.insert("data_class".to_owned(),json!(self.classification));
        }
        self.quantities.collect(self.evidence,cx,&mut quantities)?;
        self.calibration_ports.collect(&self.source["record"]["calibration"],self.evidence,cx,&mut values)?;
        self.attachments.collect(&self.source["record"], &mut values)?;
        self.uncertainty.collect(&mut quantities)?;
        self.processing.collect(&mut values)?;
        let mut parameters = json!({"name":self.name.value(cx)?,"reason":self.reason.value(cx)?,"changes":{"values":values,"quantities":quantities}});
        let operation = if self.is_import()
        {
            "import_record"
        }
        else
        {
            parameters["source"] = self.source["source"].clone();
            parameters["pin"] = self.source["pin"].clone();
            parameters["previous_record"] = self.previous_record.clone();
            "record"
        };
        Ok(json!({"expected_revision":self.revision,"draft_time_utc":self.stamp,"operation":operation,"parameters":parameters}))
    }

    fn preview(&self, project: &Project, input: &Value) -> Result<Value>
    {
        if let Some(import) = &self.import
        {
            return import.preview_measurement(project,input);
        }
        project.preview_measurement_edit(input)
    }

    fn apply(&self, project: &mut Project, review: &Review, hash: &str) -> Result<Value>
    {
        if let Some(import) = &self.import
        {
            return import.apply_measurement(project,&review.input,hash,self.command);
        }
        project.apply_measurement_review(&review.input,hash,self.command)
    }

    /// @brief 입력 중에는 편집 섹션을 표시하고 검토가 끝나면 같은 초안의 요약으로 전환한다.
    fn fields(&self, current_source: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let heading = if self.is_import() {"가져오기와 새 시료·교정 기록"}
            else if self.previous_record.is_null() {"새 시료·교정 기록"} else {"시료·교정 기록 수정"};
        let origin = self.source["source_revision"]["id"].as_str().unwrap_or_default();
        let mut panel = div().flex().flex_col().gap_2()
            .child(section_title(heading));
        if let Some(import) = &self.import
        {
            let (description,digest) = import.description();
            panel = panel.child(status("measurement-import-origin",description))
                .child(status("measurement-import-digest",format!("원문 SHA-256 {digest}")));
        }
        else
        {
            panel = panel.child(status("measurement-edit-origin",format!("고정 결과 개정 {origin}")));
        }
        panel = panel
            .child(section_review::navigation(self,cx))
            .child(input_pair(&self.name,&self.reason))
            .child(div().flex().flex_wrap().gap_2().children(CLASSIFICATIONS.iter().enumerate().map(|(index,(id,label,value))| {
                control(id,label,82 + index as isize).aria_selected(self.classification == *value)
                    .when(self.classification == *value, |button| button.bg(rgb(0xe5eefc)))
                    .on_click(cx.listener(move |workspace, _, _, cx| {
                        workspace.edit_results(|view, _| {
                            if let Some(draft) = &mut view.measurement.editor
                            {
                                draft.classification = (*value).to_owned();
                                draft.review = None;
                                view.measurement.notice = None;
                            }
                        });
                        cx.notify();
                    }))
            })));
        let fields = self.text_inputs.iter().chain(std::iter::once(&self.averages)).collect::<Vec<_>>();
        for pair in fields.chunks_exact(2)
        {
            panel = panel.child(input_pair(pair[0],pair[1]));
        }
        panel = panel.child(self.range_fields())
            .child(status("measurement-range-units","교정 대역을 1900 MHz처럼 값과 단위로 입력합니다.".to_owned()))
            .child(self.quantities.render())
            .child(self.calibration_ports.render(cx))
            .child(status("measurement-evidence-legend","바뀐 조건에 적용할 근거".to_owned()))
            .child(div().flex().flex_wrap().gap_2().children(EVIDENCE.iter().enumerate().map(|(index,(id,label,value))| {
                control(id,label,86 + index as isize).aria_selected(self.evidence == *value)
                    .when(self.evidence == *value, |button| button.bg(rgb(0xe5eefc)))
                    .on_click(cx.listener(move |workspace, _, _, cx| {
                        workspace.edit_results(|view, _| {
                            if let Some(draft) = &mut view.measurement.editor
                            {
                                draft.evidence = value;
                                draft.review = None;
                                view.measurement.notice = None;
                            }
                        });
                        cx.notify();
                    }))
            })));
        panel = panel.child(self.attachments.render(cx))
            .child(self.uncertainty.render(&self.source["descriptor"],&self.attachments,cx))
            .child(self.processing.render(current_source,cx));
        panel
    }

    /// @brief 가져오기 검토에서는 숨은 입력과 명시된 값이 보존되며 기존 기록 편집은 한 화면에서 유지한다.
    pub(super) fn render(&self, current_source: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = match (&self.import, &self.review)
        {
            (Some(import), Some(review)) if review.candidate["can_apply"] == true =>
            {
                self.registration(import, review, cx)
            }
            _ => self.fields(current_source, cx),
        };
        if let Some(review) = &self.review
        {
            let candidate = &review.candidate;
            if candidate["can_apply"] == true
            {
                let summary = &candidate["summary"];
                panel = panel.child(status("measurement-reviewed",format!("검토한 기록 {} · {} · {}",
                    summary["name"].as_str().unwrap_or_default(),summary["specimen"].as_str().unwrap_or_default(),
                    summary["calibration"].as_str().unwrap_or_default())));
                let range = &candidate["record"]["calibration"]["frequency_range_hz"]["value"];
                if let Some(values) = range.as_array()
                {
                    panel = panel.child(status("measurement-review-range",section_review::range(&self.source,review,values)));
                }
                panel = panel.child(self.quantities.review(&self.source,review));
                panel = panel.child(section_review::record(&candidate["record"]));
                panel = panel.child(self.calibration_ports.review(candidate));
                panel = panel.child(uncertainty::review(&self.source,review));
                panel = panel.child(processing::review(candidate));
            }
            for (index, issue) in array(&candidate["issues"]).iter().enumerate()
            {
                let name = format!("measurement-edit-issue-{index}");
                let message = format!("{} {}",issue["code"].as_str().unwrap_or_default(),issue["message"].as_str().unwrap_or_default());
                panel = panel.child(div().id(name.clone()).accessibility_id(name).role(Role::Alert).aria_label(message.clone()).child(message));
            }
        }
        panel.child(self.actions(cx))
    }
}

fn original_text(value: &Value) -> String
{
    value.as_str().unwrap_or_default().to_owned()
}

pub(super) fn value_and_unit<'a>(value: &'a str, error: &'static str) -> Result<(&'a str,&'a str)>
{
    let mut tokens = value.split_whitespace();
    if let (Some(text),Some(unit),None) = (tokens.next(),tokens.next(),tokens.next())
    {
        return Ok((text,unit));
    }
    Err(Error::Unit(error))
}

pub(super) fn input_pair(first: &Input, second: &Input) -> Div
{
    div().flex().gap(px(12.)).child(first.render()).child(second.render())
}

pub(super) fn begin(workspace: &mut Workspace, source: &Value, editing: bool, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.edit_results(|result, project| {
        let view = &mut result.measurement;
        if !view.can_edit() || view.has_draft() || (editing && !view.selected_latest)
        {
            return None;
        }
        let source = if editing {&view.detail} else {source};
        if !source["source"].is_object() || !source["pin"].is_object()
        {
            view.notice = Some((Error::Schema("기록할 고정 결과를 먼저 선택하십시오.").to_string(),true));
            return None;
        }
        let previous_record = if editing {view.selection.clone()} else {Value::Null};
        match Draft::open(view, source, previous_record, project, &scroll, window, cx)
        {
            Ok(draft) =>
            {
                let focus = draft.name.entity.read(cx).focus.clone();
                draft.name.anchor.scroll_to(window,cx);
                view.editor = Some(draft);
                view.notice = None;
                Some(focus)
            }
            Err(error) =>
            {
                view.notice = Some((error.to_string(),true));
                None
            }
        }
    }).flatten();
    focus(next,window,cx);
}

pub(in crate::result_view) fn begin_import(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.edit_results(|result, project| {
        if result.measurement.has_draft()
        {
            result.import.measurement_import_problem("열린 측정 기록 또는 정렬 초안을 먼저 적용하거나 취소하십시오.".to_owned());
            return None;
        }
        let import = result.import.take_measurement_import()?;
        if import.review()["revision_id"] != json!(project.head())
        {
            result.import.restore_measurement_import(import);
            result.import.measurement_import_problem("가져오기 검토 뒤 편집 개정이 바뀌었습니다. 원문을 다시 선택하십시오.".to_owned());
            return None;
        }
        result.measurement.open(project,Scope::Current);
        match Draft::open(&result.measurement,import.review(),Value::Null,project,&scroll,window,cx)
        {
            Ok(mut draft) =>
            {
                draft.import = Some(import);
                let next = import_focus(&draft,window,cx);
                result.measurement.editor = Some(draft);
                result.measurement.notice = None;
                result.tab = Tab::Measurement;
                Some(next)
            }
            Err(error) =>
            {
                result.import.restore_measurement_import(import);
                result.import.measurement_import_problem(error.to_string());
                None
            }
        }
    }).flatten();
    focus(next,window,cx);
}

pub(in crate::result_view) fn resume_import(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|result, _| {
        let draft = result.measurement.editor.as_ref().filter(|draft| draft.is_import())?;
        result.tab = Tab::Measurement;
        Some(import_focus(draft,window,cx))
    }).flatten();
    focus(next,window,cx);
}

fn import_focus(draft: &Draft, window: &mut Window, cx: &mut Context<Workspace>) -> FocusHandle
{
    if draft.review.as_ref().is_some_and(|review| review.candidate["can_apply"] == true)
    {
        let start = &draft.registration_start;
        reveal_focus(start.focus.clone(), start.anchor.clone(), window, cx);
        return start.focus.clone();
    }
    let next = draft.name.handle(cx);
    reveal_focus(next.clone(),draft.name.anchor.clone(),window,cx);
    next
}

/// @brief 새 검토 표가 배치된 뒤 초점이 있는 조작 위치를 창에 표시한다.
pub(in crate::result_view) fn reveal_focus(handle: FocusHandle, anchor: ScrollAnchor, window: &mut Window, cx: &mut Context<Workspace>)
{
    cx.on_next_frame(window,move |_,window,cx| {
        if handle.is_focused(window)
        {
            anchor.scroll_to(window,cx);
            window.on_next_frame(|window,_| window.refresh());
        }
    });
}

fn review_click(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|result, project| {
        let view = &mut result.measurement;
        let draft = view.editor.as_mut()?;
        draft.review = None;
        draft.review_id = Some(Uuid::new_v4());
        draft.range_error = None;
        draft.quantities.invalid = None;
        view.notice = None;
        let outcome = draft.input(cx).and_then(|input| {
            let candidate = draft.preview(project,&input)?;
            Ok(Review {input,candidate})
        });
        match outcome
        {
            Ok(review) =>
            {
                let valid = review.candidate["can_apply"] == true;
                draft.review = Some(review);
                if valid && draft.is_import()
                {
                    let start = &draft.registration_start;
                    return Some((start.focus.clone(), start.anchor.clone()));
                }
                valid.then(|| (draft.apply_focus.clone(),draft.actions_anchor.clone()))
            }
            Err(error) =>
            {
                if draft.quantities.focus_problem(&error, window, cx)
                {
                    return None;
                }
                if let Some(side) = range::Endpoint::from_error(&error)
                {
                    draft.range_error = Some(side);
                    if let Some(focus) = draft.range_input(side).select_for_correction(window, cx)
                    {
                        focus.focus(window, cx);
                    }
                    return None;
                }
                view.notice = Some((error.to_string(),true));
                draft.is_import().then(|| (draft.review_focus.clone(), draft.actions_anchor.clone()))
            }
        }
    }).flatten();
    if let Some((handle,anchor)) = next
    {
        handle.focus(window,cx);
        reveal_focus(handle,anchor,window,cx);
    }
    cx.notify();
}

fn apply_click(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|result, project| {
        let view = &mut result.measurement;
        let draft = view.editor.as_mut()?;
        let reviewed = draft.review.as_ref()?;
        let outcome = (|| -> Result<Value> {
            let current = draft.input(cx)?;
            if current != reviewed.input
            {
                return Err(Error::Conflict("검토 후 기록 입력이 바뀌었습니다. 다시 검토하십시오."));
            }
            let hash = reviewed.candidate["review_hash"].as_str().ok_or(Error::Conflict("적용할 검토 해시가 없습니다."))?;
            draft.apply(project,reviewed,hash)
        })();
        match outcome
        {
            Ok(reference) =>
            {
                let from_import = draft.is_import();
                view.editor = None;
                view.read_page(project,project.head(),0);
                view.select(project,reference);
                view.selected_latest = !view.detail.is_null();
                if view.selected_latest
                {
                    let message = if from_import {"복소 자료와 측정 기록을 같은 편집 개정에 적용했습니다."}
                        else {"새 측정 기록을 편집 개정에 적용했습니다."};
                    view.notice = Some((message.to_owned(),false));
                    Some(view.revise_focus.handle())
                }
                else
                {
                    None
                }
            }
            Err(error) =>
            {
                view.notice = Some((error.to_string(),true));
                draft.review = None;
                if draft.is_import()
                {
                    reveal_focus(draft.review_focus.clone(), draft.actions_anchor.clone(), window, cx);
                }
                Some(draft.review_focus.clone())
            }
        }
    }).flatten();
    focus(next,window,cx);
}

fn cancel(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|result, _| {
        let view = &mut result.measurement;
        let draft = view.editor.take()?;
        view.notice = None;
        if let Some(import) = draft.import
        {
            result.tab = Tab::Import;
            Some(result.import.restore_measurement_import(import))
        }
        else if draft.previous_record.is_null()
        {
            Some(view.create_focus.clone())
        }
        else
        {
            Some(view.revise_focus.handle())
        }
    }).flatten();
    focus(next,window,cx);
}

pub(in crate::result_view) fn focus(next: Option<FocusHandle>, window: &mut Window, cx: &mut Context<Workspace>)
{
    if let Some(focus) = next
    {
        focus.focus(window,cx);
    }
    cx.notify();
}
