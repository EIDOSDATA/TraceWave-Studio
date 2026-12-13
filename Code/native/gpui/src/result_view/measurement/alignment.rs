//! @brief 고정 측정 자료의 포트 순열과 선형 RI 보간을 검토하고 계보를 읽는다.

mod diagnostics;
mod form;
mod history;
mod navigation;

use history::{History, open_history};
use super::{confirmation::Confirmation, navigation::{Navigation, selected, trigger}};

use super::editor::{AnchoredControl, Input, Review, focus, input_pair, reveal_focus, value_and_unit};
use super::{array, identity, status, table};
use crate::result_view::{Tab, workbench::command};
use crate::result_view::network::{impedance, sample_state, scalar};
use crate::workspace::{FocusTarget, Workspace, control, named_control, section_title};
use gpui::{App, Context, Div, FocusHandle, Role, ScrollHandle, Subscription, Window, div, prelude::*};
use serde_json::{Value, json};
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

const HISTORY_PAGE: usize = 8;

pub(super) struct AlignmentView
{
    draft: Option<Draft>,
    history: Option<History>,
    open_focus: FocusHandle,
}

impl AlignmentView
{
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self {draft:None,history:None,open_focus:cx.focus_handle().tab_index(47).tab_stop(true)}
    }

    pub(super) fn has_draft(&self) -> bool
    {
        self.draft.is_some()
    }

    pub(super) fn close_history(&mut self)
    {
        self.history = None;
    }

    pub(super) fn entry_handle(&self) -> Option<FocusHandle>
    {
        if let Some(draft) = &self.draft
        {
            if draft.confirmation.visible
            {
                return Some(draft.confirmation.keep.handle());
            }
            return Some(draft.review_button.focus.clone());
        }
        self.history.as_ref().map(|_| self.open_focus.clone())
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        if let Some(draft) = &self.draft
        {
            return Some(draft.render(cx));
        }
        self.history.as_ref().map(|history| history.render(&self.open_focus,cx))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Grid
{
    Unchanged,
    Explicit,
    Range,
}

#[derive(Clone, Copy)]
enum Operation
{
    Ports,
    Reference,
    Interpolation,
}

impl Operation
{
    fn label(self) -> &'static str
    {
        match self
        {
            Self::Ports => "포트 순열",
            Self::Reference => "Z0 재정규화",
            Self::Interpolation => "선형 RI 보간",
        }
    }

    fn index(self) -> usize
    {
        match self
        {
            Self::Ports => 0,
            Self::Reference => 1,
            Self::Interpolation => 2,
        }
    }
}

struct Draft
{
    source: Value,
    record: Value,
    revision: Uuid,
    stamp: String,
    command: Uuid,
    order: Vec<usize>,
    grid: Grid,
    renormalize: bool,
    references: Vec<Input>,
    operations: [Operation; 3],
    operation_controls: [[AnchoredControl; 2]; 3],
    name: Input,
    reason: Input,
    evidence: Input,
    frequencies: Input,
    start: Input,
    stop: Input,
    count: Input,
    gap: Input,
    review: Option<Review>,
    review_button: AnchoredControl,
    apply_button: AnchoredControl,
    confirmation: Confirmation,
    port_focus: Vec<[FocusTarget; 2]>,
    grid_focus: [FocusTarget; 3],
    reference_focus: FocusTarget,
    _changes: Vec<Subscription>,
}

impl Draft
{
    fn new(source: &Value, record: Value, revision: Uuid, stamp: String, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Self
    {
        let mut field = |id,label,tab| Input::new(id,label,String::new(),tab,scroll,window,cx);
        let name = field("measurement-align-name","파생 자료 이름",70);
        let reason = field("measurement-align-reason","정렬 사유",71);
        let evidence = field("measurement-align-evidence","원본 출처",72);
        let frequencies = field("measurement-align-frequencies","명시 주파수 (값과 단위, 쉼표로 구분)",79);
        let start = field("measurement-align-start","선형 격자 첫 주파수",79);
        let stop = field("measurement-align-stop","선형 격자 마지막 주파수",80);
        let count = field("measurement-align-count","표본 수",81);
        let gap = field("measurement-align-gap","보간 최대 간격 (값과 단위)",82);
        let descriptor = &source["descriptor"];
        let order: Vec<_> = (0..array(&descriptor["port_ids"]).len()).collect();
        let references = if descriptor["parameter_kind"] == "S"
        {
            order.iter().map(|&index|
            {
                let port = descriptor["port_names"][index].as_str().unwrap_or("이름 미정");
                Input::new(format!("measurement-align-z0-{index}"),format!("원래 {}번 {port} 기준 임피던스 (ohm, kohm)",index + 1),
                    String::new(),76,scroll,window,cx)
            }).collect()
        }
        else
        {
            Vec::new()
        };
        let changes = [&name, &reason, &evidence, &frequencies, &start, &stop, &count, &gap].into_iter()
            .chain(references.iter()).map(|input| input.observe_change(cx, invalidate_review)).collect();
        let port_focus = order.iter().map(|_| [73, 74].map(|index| FocusTarget::new(index, window, cx))).collect();
        let operation_controls = std::array::from_fn(|_| std::array::from_fn(|_| AnchoredControl::new(83,scroll,window,cx)));
        Self {source:source.clone(),record,revision,stamp,command:Uuid::new_v4(),order,grid:Grid::Unchanged,renormalize:false,references,operation_controls,
            confirmation: Confirmation::new(92, window, cx), port_focus, _changes: changes,
            grid_focus: [77, 77, 77].map(|index| FocusTarget::new(index, window, cx)),
            reference_focus: FocusTarget::new(75, window, cx),
            operations:[Operation::Ports,Operation::Reference,Operation::Interpolation],
            name,reason,evidence,frequencies,start,stop,count,gap,review:None,
            review_button:AnchoredControl::new(90,scroll,window,cx),apply_button:AnchoredControl::new(91,scroll,window,cx)}
    }

    /// @brief 연산 순서의 포트 위치에 맞춰 원래 포트별 Z0와 보간 입력을 전달한다.
    fn input(&self, cx: &App) -> Result<Value>
    {
        let mut operations = Vec::new();
        let mut ports: Vec<_> = (0..self.order.len()).collect();
        for operation in self.operations.into_iter().filter(|operation| self.active(*operation))
        {
            let input = match operation
            {
                Operation::Ports =>
                {
                    ports.clone_from(&self.order);
                    json!({"kind":"permute_ports","order":self.order})
                }
                Operation::Reference =>
                {
                    let references = ports.iter().map(|&index|
                    {
                        let value = self.references[index].value(cx)?;
                        let (text,unit) = value_and_unit(value,"모든 포트의 기준 임피던스를 값과 단위로 입력하십시오.")?;
                        Ok(json!({"text":text,"unit":unit,"source_refs":[]}))
                    }).collect::<Result<Vec<_>>>()?;
                    json!({"kind":"renormalize","references":references})
                }
                Operation::Interpolation => self.interpolation(cx)?,
            };
            operations.push(input);
        }
        if operations.is_empty()
        {
            return Err(Error::Schema("포트 순서 변경, 기준 임피던스 재정규화 또는 선형 RI 보간을 지정하십시오."));
        }
        let evidence = self.evidence.value(cx)?;
        let sources: Vec<_> = (!evidence.trim().is_empty()).then_some(evidence).into_iter().collect();
        Ok(json!({"expected_revision":self.revision,"draft_time_utc":self.stamp,"operation":"align",
            "parameters":{"source":self.source["source"],"pin":self.source["pin"],"record":self.record,"name":self.name.value(cx)?,
                "specification":{"schema":"rfad.measurement-alignment-input/0.1","operations":operations,
                    "reason":self.reason.value(cx)?,"source_refs":sources}}}))
    }

    fn active(&self, operation: Operation) -> bool
    {
        match operation
        {
            Operation::Ports => self.order.iter().copied().ne(0..self.order.len()),
            Operation::Reference => self.renormalize,
            Operation::Interpolation => self.grid != Grid::Unchanged,
        }
    }

    fn interpolation(&self, cx: &App) -> Result<Value>
    {
        let frequencies = match self.grid
        {
            Grid::Unchanged => return Err(Error::Conflict("선형 RI 보간 격자를 선택하십시오.")),
            Grid::Explicit =>
            {
                let values = self.frequencies.value(cx)?.split(',').map(alignment_quantity).collect::<Result<Vec<_>>>()?;
                json!({"mode":"explicit","values":values})
            }
            Grid::Range =>
            {
                let count = self.count.value(cx)?.trim().parse::<u64>()
                    .map_err(|_| Error::Schema("선형 격자의 표본 수를 정수로 입력하십시오."))?;
                json!({"mode":"range","start":alignment_quantity(self.start.value(cx)?)?,
                    "stop":alignment_quantity(self.stop.value(cx)?)?,"count":count})
            }
        };
        Ok(json!({"kind":"linear_ri","frequencies":frequencies,"max_gap":alignment_quantity(self.gap.value(cx)?)?}))
    }

}

pub(super) fn begin(workspace: &mut Workspace, selected: Option<&Value>, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.edit_results(|view, project|
    {
        if view.has_edit_draft()
        {
            return None;
        }
        let measurement = &mut view.measurement;
        let source = selected.unwrap_or(&measurement.detail);
        if !source["pin"].is_object() || !source["source"].is_object()
        {
            measurement.notice = Some((Error::Schema("정렬할 고정 원본을 선택하십시오.").to_string(),true));
            return None;
        }
        let Some(stamp) = measurement.page["form"]["draft_time_utc"].as_str() else
        {
            measurement.notice = Some((Error::Integrity("정렬 초안의 작성 시각이 없습니다.").to_string(),true));
            return None;
        };
        let record = if selected.is_some()
        {
            Value::Null
        }
        else
        {
            measurement.selection.clone()
        };
        let draft = Draft::new(source,record,project.head(),stamp.to_owned(),&scroll,window,cx);
        let focus = draft.name.handle(cx);
        reveal_focus(focus.clone(),draft.name.anchor.clone(),window,cx);
        measurement.alignment.close_history();
        measurement.alignment.draft = Some(draft);
        measurement.notice = None;
        Some(focus)
    }).flatten();
    focus(next,window,cx);
}

fn review_click(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|view, project|
    {
        let measurement = &mut view.measurement;
        let draft = measurement.alignment.draft.as_mut()?;
        if let Some(handle) = draft.composing(cx)
        {
            return Some(handle);
        }
        measurement.notice = None;
        draft.review = None;
        match draft.input(cx).and_then(|input| project.preview_measurement_edit(&input).map(|candidate| Review {input,candidate}))
        {
            Ok(review) =>
            {
                let ready = review.candidate["can_apply"] == true;
                draft.review = Some(review);
                let button = if ready
                {
                    &draft.apply_button
                }
                else
                {
                    &draft.review_button
                };
                reveal_focus(button.focus.clone(), button.anchor.clone(), window, cx);
                Some(button.focus.clone())
            }
            Err(error) =>
            {
                measurement.notice = Some((error.to_string(), true));
                Some(draft.review_button.focus.clone())
            }
        }
    }).flatten();
    focus(next, window, cx);
}

fn apply_click(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.edit_results(|view, project|
    {
        let measurement = &mut view.measurement;
        let draft = measurement.alignment.draft.as_mut()?;
        let review = draft.review.as_ref()?;
        let outcome = (||
        {
            if draft.confirmation.visible || draft.input(cx)? != review.input
            {
                return Err(Error::Conflict("검토 후 정렬 입력이 바뀌었습니다. 다시 검토하십시오."));
            }
            let hash = review.candidate["review_hash"].as_str().ok_or(Error::Conflict("정렬 검토 해시가 없습니다."))?;
            project.apply_measurement_review(&review.input,hash,draft.command)
        })();
        match outcome
        {
            Ok(reference) =>
            {
                measurement.alignment.draft = None;
                measurement.read_page(project,project.head(),0);
                measurement.alignment.history = open_history(project,&reference,&mut measurement.notice,&scroll,window,cx);
                if measurement.alignment.history.is_some()
                {
                    measurement.notice = Some(("정렬 파생 자료와 표본 계보를 같은 편집 개정에 적용했습니다.".to_owned(),false));
                    return Some((measurement.alignment.open_focus.clone(),true));
                }
                None
            }
            Err(error) =>
            {
                measurement.notice = Some((error.to_string(),true));
                draft.review = None;
                let button = &draft.review_button;
                reveal_focus(button.focus.clone(),button.anchor.clone(),window,cx);
                Some((button.focus.clone(),false))
            }
        }
    }).flatten();
    if let Some((handle,history)) = next
    {
        if history
        {
            workspace.scroll.set_offset(Default::default());
        }
        focus(Some(handle),window,cx);
    }
    else
    {
        cx.notify();
    }
}

fn alignment_quantity(input: &str) -> Result<Value>
{
    let (text,unit) = value_and_unit(input,"정렬 주파수와 보간 간격을 값과 단위로 입력하십시오.")?;
    Ok(json!({"text":text,"unit":unit,"source_refs":[]}))
}

/// @brief 이름과 수량을 수정한 뒤 이전 검토에서 얻은 파생 자료를 게시하지 않는다.
fn invalidate_review(workspace: &mut Workspace, cx: &mut Context<Workspace>)
{
    workspace.update_results(|view, _|
    {
        let measurement = &mut view.measurement;
        if let Some(draft) = &mut measurement.alignment.draft
            && draft.review.as_ref().is_some_and(|review| draft.input(cx).ok().as_ref() != Some(&review.input))
        {
            draft.review = None;
            measurement.notice = Some((Error::Conflict("검토 후 정렬 입력이 바뀌었습니다. 다시 검토하십시오.").to_string(), true));
        }
    });
    cx.notify();
}

pub(super) fn list(rows: &Value, navigation: &Navigation, cx: &mut Context<Workspace>) -> Div
{
    history::list(rows, navigation, cx)
}

fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or("미정")
}

fn number_text(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "—".to_owned(),scalar)
}

fn frequency_text(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "—".to_owned(),|hz| format!("{} GHz",scalar(hz / 1e9)))
}
