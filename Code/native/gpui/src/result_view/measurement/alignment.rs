//! @brief 고정 측정 자료의 포트 순열과 선형 RI 보간을 검토하고 계보를 읽는다.

use super::editor::{AnchoredControl, Input, Review, focus, input_pair, reveal_focus, value_and_unit};
use super::{array, identity, status, table};
use crate::result_view::{Tab, action, source_button};
use crate::result_view::network::{sample_state, scalar};
use crate::workspace::{Workspace, control, section_title};
use gpui::{App, ClickEvent, Context, Div, FocusHandle, Role, ScrollHandle, Window, div, prelude::*, rgb};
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

struct Draft
{
    source: Value,
    record: Value,
    revision: Uuid,
    stamp: String,
    command: Uuid,
    order: Vec<usize>,
    grid: Grid,
    interpolate_first: bool,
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
        let order = (0..array(&source["descriptor"]["port_ids"]).len()).collect();
        Self {source:source.clone(),record,revision,stamp,command:Uuid::new_v4(),order,grid:Grid::Unchanged,interpolate_first:false,
            name,reason,evidence,frequencies,start,stop,count,gap,review:None,
            review_button:AnchoredControl::new(90,scroll,window,cx),apply_button:AnchoredControl::new(91,scroll,window,cx)}
    }

    /// @brief 사용자가 바꾼 순열과 단위가 있는 보간 입력을 명시 순서로 보낸다.
    fn input(&self, cx: &App) -> Result<Value>
    {
        let mut operations = Vec::new();
        if self.order.iter().copied().ne(0..self.order.len())
        {
            operations.push(json!({"kind":"permute_ports","order":self.order}));
        }
        let frequencies = match self.grid
        {
            Grid::Unchanged => Value::Null,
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
        if !frequencies.is_null()
        {
            operations.push(json!({"kind":"linear_ri","frequencies":frequencies,"max_gap":alignment_quantity(self.gap.value(cx)?)?}));
        }
        if operations.is_empty()
        {
            return Err(Error::Schema("포트 순서를 바꾸거나 선형 RI 보간을 선택하십시오."));
        }
        if self.interpolate_first && operations.len() == 2
        {
            operations.reverse();
        }
        let evidence = self.evidence.value(cx)?;
        let sources: Vec<_> = (!evidence.trim().is_empty()).then_some(evidence).into_iter().collect();
        Ok(json!({"expected_revision":self.revision,"draft_time_utc":self.stamp,"operation":"align",
            "parameters":{"source":self.source["source"],"pin":self.source["pin"],"record":self.record,"name":self.name.value(cx)?,
                "specification":{"schema":"rfad.measurement-alignment-input/0.1","operations":operations,
                    "reason":self.reason.value(cx)?,"source_refs":sources}}}))
    }

    fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let original = self.source["summary"]["name"].as_str().or_else(|| self.source["label"].as_str()).unwrap_or("고정 원본");
        let descriptor = &self.source["descriptor"];
        let mut panel = div().flex().flex_col().gap_2().child(section_title("측정 자료 정렬"))
            .child(status("measurement-align-source",format!("{original} · SHA-256 {}",text(&self.source["pin"]["dataset_sha256"]))))
            .child(input_pair(&self.name,&self.reason)).child(self.evidence.render())
            .child(section_title("파생 자료의 포트 순서"))
            .children(self.order.iter().copied().enumerate().map(|(index,source)| {
                let port = descriptor["port_names"][source].as_str().unwrap_or("이름 미정");
                let label = format!("{}번 포트 · 원래 {}번 {port}",index + 1,source + 1);
                div().flex().flex_wrap().gap_2().child(status(format!("measurement-align-port-{index}"),label.clone()))
                    .when(index > 0, |row| row.child(source_button(format!("measurement-align-up-{index}"),format!("{label} 위로 이동"),49,false)
                        .on_click(change(cx,move |draft| draft.order.swap(index,index-1)))))
                    .when(index + 1 < self.order.len(), |row| row.child(source_button(format!("measurement-align-down-{index}"),format!("{label} 아래로 이동"),49,false)
                        .on_click(change(cx,move |draft| draft.order.swap(index,index+1)))))
            }))
            .child(section_title("주파수 격자"))
            .child(div().flex().flex_wrap().gap_2().children([
                ("measurement-align-grid-unchanged","원래 표본",Grid::Unchanged),
                ("measurement-align-grid-list","명시 주파수 보간",Grid::Explicit),
                ("measurement-align-grid-range","선형 격자 보간",Grid::Range),
            ].into_iter().map(|(id,label,grid)| control(id,label,77).aria_selected(grid == self.grid)
                .when(grid == self.grid,|button| button.bg(rgb(0xe5eefc)))
                .on_click(change(cx,move |draft| draft.grid = grid)))));
        panel = match self.grid
        {
            Grid::Unchanged => panel,
            Grid::Explicit => panel.child(self.frequencies.render()).child(self.gap.render()),
            Grid::Range => panel.child(input_pair(&self.start,&self.stop)).child(input_pair(&self.count,&self.gap)),
        };
        if self.grid != Grid::Unchanged && self.order.iter().copied().ne(0..self.order.len())
        {
            let label = if self.interpolate_first {"연산 순서 · RI 보간, 포트 순열"} else {"연산 순서 · 포트 순열, RI 보간"};
            panel = panel.child(div().flex().flex_wrap().gap_2()
                .child(status("measurement-align-operation-order-label",label.to_owned()))
                .child(control("measurement-align-operation-order","연산 순서 바꾸기",83)
                    .on_click(change(cx, |draft| draft.interpolate_first = !draft.interpolate_first))));
        }
        if let Some(review) = &self.review
        {
            panel = panel.child(review_table(review));
        }
        panel.child(div().flex().flex_wrap().gap_2()
            .child(control("measurement-align-review","정렬 검토",90).track_focus(&self.review_button.focus)
                .anchor_scroll(Some(self.review_button.anchor.clone())).on_click(cx.listener(review_click)))
            .when(self.review.as_ref().is_some_and(|review| review.candidate["can_apply"] == true), |row| row
                .child(control("measurement-align-apply","정렬 파생 자료 적용",91).track_focus(&self.apply_button.focus)
                    .anchor_scroll(Some(self.apply_button.anchor.clone())).on_click(cx.listener(apply_click))))
            .child(control("measurement-align-cancel","정렬 취소",92).on_click(action(cx, |view, _| {
                view.measurement.alignment.draft = None;
                view.measurement.notice = None;
            }))))
    }
}

fn change(cx: &mut Context<Workspace>, update: impl Fn(&mut Draft) + 'static)
    -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static
{
    action(cx,move |view, _| {
        if let Some(draft) = &mut view.measurement.alignment.draft
        {
            update(draft);
            draft.review = None;
            view.measurement.notice = None;
        }
    })
}

pub(super) fn begin(workspace: &mut Workspace, selected: Option<&Value>, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.edit_results(|view, project| {
        let measurement = &mut view.measurement;
        if measurement.has_draft()
        {
            return None;
        }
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
        let record = if selected.is_some() {Value::Null} else {measurement.selection.clone()};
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

fn review_click(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|view, project| {
        let measurement = &mut view.measurement;
        let draft = measurement.alignment.draft.as_mut()?;
        measurement.notice = None;
        draft.review = None;
        match draft.input(cx).and_then(|input| project.preview_measurement_edit(&input).map(|candidate| Review {input,candidate}))
        {
            Ok(review) =>
            {
                let ready = review.candidate["can_apply"] == true;
                draft.review = Some(review);
                ready.then(|| (draft.apply_button.focus.clone(),draft.apply_button.anchor.clone()))
            }
            Err(error) =>
            {
                measurement.notice = Some((error.to_string(),true));
                None
            }
        }
    }).flatten();
    if let Some((handle,anchor)) = next
    {
        reveal_focus(handle.clone(),anchor,window,cx);
        focus(Some(handle),window,cx);
    }
    else
    {
        cx.notify();
    }
}

fn apply_click(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.edit_results(|view, project| {
        let measurement = &mut view.measurement;
        let draft = measurement.alignment.draft.as_mut()?;
        let review = draft.review.as_ref()?;
        let outcome = (|| {
            if draft.input(cx)? != review.input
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

fn review_table(review: &Review) -> Div
{
    let candidate = &review.candidate;
    let mut panel = div().flex().flex_col().gap_1();
    if candidate["can_apply"] == true
    {
        let ports = array(&candidate["descriptor"]["port_names"]).iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
        let count = candidate["page"]["total"].as_u64().unwrap_or(0);
        panel = panel.child(status("measurement-align-preview-label",format!("검토한 포트 순서 {ports} · 복소 표본 {count}개")));
        let samples = array(&candidate["page"]["samples"]).iter().take(HISTORY_PAGE).enumerate().map(|(index,row)| {
            (format!("measurement-align-preview-{index}"),vec![frequency_text(&row["frequency_hz"]),number_text(&row["real"]),
                number_text(&row["imag"]),sample_state(&row["status"]).to_owned()])
        }).collect();
        panel = panel.child(table("measurement-align-preview","정렬 후보의 첫 회로망 채널",&["주파수","실수","허수","상태"],samples));
    }
    panel.children(array(&candidate["issues"]).iter().enumerate().map(|(index,issue)| {
        let id = format!("measurement-align-issue-{index}");
        let message = format!("{} {}",text(&issue["code"]),text(&issue["message"]));
        div().id(id.clone()).accessibility_id(id).role(Role::Alert).aria_label(message.clone()).child(message)
    }))
}

struct History
{
    reference: Value,
    summary: Value,
    page: Value,
    previous: AnchoredControl,
    next: AnchoredControl,
}

impl History
{
    fn render(&self, open_focus: &FocusHandle, cx: &mut Context<Workspace>) -> Div
    {
        let source = self.summary["source"].clone();
        let origin = &self.summary["input"]["pin"]["dataset_sha256"];
        let record = &self.summary["input"]["record"];
        let rows = array(&self.page["items"]);
        let offset = self.page["offset"].as_u64().unwrap_or(0);
        let total = self.page["total"].as_u64().unwrap_or(0);
        div().flex().flex_col().gap_2().child(section_title("정렬 표본 계보"))
            .child(status("measurement-alignment-summary",format!("{} · 생성 개정 {}",
                text(&self.summary["name"]),text(&self.reference["revision_id"]))))
            .child(status("measurement-alignment-origin",format!("원래 복소 자료 SHA-256 {}",text(origin))))
            .when(!record.is_null(), |panel| panel.child(status("measurement-alignment-original-record",
                format!("원래 측정 기록 {} · SHA-256 {}",text(&record["id"]),text(&record["sha256"])))))
            .child(status("measurement-alignment-reason",
                format!("정렬 사유 {}",text(&self.summary["normalized_specification"]["reason"]))))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("measurement-alignment-open","정렬 파생 결과 열기",47).track_focus(open_focus)
                    .on_click(action(cx,move |view, project| {
                        view.tab = Tab::Network;
                        view.select(project,source.clone());
                    })))
                .child(control("measurement-alignment-back","측정 기록으로 돌아가기",48)
                    .on_click(action(cx,|view, _| {
                        view.measurement.alignment.close_history();
                        view.measurement.notice = None;
                    }))))
            .child(table("measurement-alignment-lineage","봉인한 정렬 표본 계보",
                &["연산","종류","주파수","원래 순번","오른쪽 가중치"],rows.iter().enumerate().map(|(index,row)| {
                    let indices = array(&row["source_indices"]).iter().map(Value::to_string).collect::<Vec<_>>().join(", ");
                    (format!("measurement-alignment-lineage-{}",offset as usize + index),vec![number_text(&row["operation"]),
                        text(&row["kind"]).to_owned(),frequency_text(&row["frequency_hz"]),indices,number_text(&row["weight"])])
                }).collect()))
            .child(status("measurement-alignment-page",format!("계보 {}–{} / {total}행",offset + 1,offset + rows.len() as u64)))
            .child(div().flex().gap_2()
                .when(offset > 0, |row| row.child(control("measurement-alignment-prev","이전 계보",60)
                    .track_focus(&self.previous.focus).anchor_scroll(Some(self.previous.anchor.clone()))
                    .on_click(cx.listener(move |workspace, _, window, cx| {
                        page_lineage(workspace,(offset as usize).saturating_sub(HISTORY_PAGE),false,window,cx);
                    }))))
                .when_some(self.page["next_offset"].as_u64(), |row, next| row.child(control("measurement-alignment-next","다음 계보",61)
                    .track_focus(&self.next.focus).anchor_scroll(Some(self.next.anchor.clone()))
                    .on_click(cx.listener(move |workspace, _, window, cx| page_lineage(workspace,next as usize,true,window,cx))))))
    }
}

pub(super) fn list(rows: &Value, cx: &mut Context<Workspace>) -> Div
{
    let rows = array(rows);
    div().flex().flex_col().gap_2().when(!rows.is_empty(), |panel| panel.child(section_title("측정 정렬 이력"))
        .child(div().flex().flex_wrap().gap_2().children(rows.iter().enumerate().map(|(index,row)| {
            let reference = row["record_ref"].clone();
            source_button(format!("measurement-alignment-history-{index}"),format!("{} 정렬 계보 열기",text(&row["name"])),37,false)
                .on_click(cx.listener(move |workspace, _, window, cx| {
                    let scroll = workspace.scroll.clone();
                    let next = workspace.update_results(|view, project| {
                        let measurement = &mut view.measurement;
                        measurement.alignment.history = open_history(project,&reference,&mut measurement.notice,&scroll,window,cx);
                        measurement.alignment.history.as_ref().map(|_| measurement.alignment.open_focus.clone())
                    }).flatten();
                    if next.is_some()
                    {
                        workspace.scroll.set_offset(Default::default());
                    }
                    focus(next,window,cx);
                }))
        }))))
}

fn open_history(project: &Project, reference: &Value, notice: &mut Option<(String,bool)>, scroll: &ScrollHandle,
    window: &mut Window, cx: &mut Context<Workspace>) -> Option<History>
{
    let outcome: Result<History> = (|| {
        Ok(History {reference:reference.clone(),summary:section(project,reference,"summary",0)?,page:section(project,reference,"lineage",0)?,
            previous:AnchoredControl::new(60,scroll,window,cx),next:AnchoredControl::new(61,scroll,window,cx)})
    })();
    match outcome
    {
        Ok(history) =>
        {
            *notice = None;
            Some(history)
        }
        Err(error) =>
        {
            *notice = Some((error.to_string(),true));
            None
        }
    }
}

fn page_lineage(workspace: &mut Workspace, offset: usize, forward: bool, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view, project| {
        let measurement = &mut view.measurement;
        let history = measurement.alignment.history.as_mut()?;
        match section(project,&history.reference,"lineage",offset)
        {
            Ok(page) =>
            {
                let button = if page["next_offset"].is_number() && (forward || offset == 0) {&history.next} else {&history.previous};
                history.page = page;
                measurement.notice = None;
                Some((button.focus.clone(),button.anchor.clone()))
            }
            Err(error) =>
            {
                measurement.notice = Some((error.to_string(),true));
                None
            }
        }
    }).flatten();
    if let Some((handle,anchor)) = next
    {
        reveal_focus(handle.clone(),anchor,window,cx);
        focus(Some(handle),window,cx);
    }
    else
    {
        cx.notify();
    }
}

fn section(project: &Project, reference: &Value, section: &str, offset: usize) -> Result<Value>
{
    let revision = identity(&reference["revision_id"])?;
    let id = identity(&reference["id"])?;
    let digest = reference["sha256"].as_str().ok_or(Error::Integrity("정렬 이력의 SHA-256이 없습니다."))?;
    project.read_measurement_history(revision,id,digest,&json!({"collection":"alignments","section":section,"offset":offset,"limit":HISTORY_PAGE}))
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
