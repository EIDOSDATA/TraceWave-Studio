//! @brief 고정 측정 비교 보고서를 검토하고 최초 생성 개정의 봉인 내용을 표시한다.

use gpui::{App, ClickEvent, Context, Div, FocusHandle, Role, ScrollHandle, Stateful, Window, div, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

use super::editor::{AnchoredControl, Input, Review, focus, reveal_focus};
use super::{array, identity, status, table};
use crate::result_view::comparison::{comparison_conditions_panel, conditions, difference_text, measurement_context};
use crate::result_view::{Tab, action, source_button};
use crate::workspace::{Workspace, control, section_title};

const PAGE_SIZE: usize = 8;

pub(in crate::result_view) struct ReportView
{
    draft: Option<Draft>,
    history: Option<History>,
    notice: Option<(String, bool)>,
    prepare: FocusHandle,
    back: FocusHandle,
}

impl ReportView
{
    pub(in crate::result_view) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self {draft:None,history:None,notice:None,prepare:cx.focus_handle().tab_index(101).tab_stop(true),
            back:cx.focus_handle().tab_index(72).tab_stop(true)}
    }

    pub(in crate::result_view) fn has_draft(&self) -> bool
    {
        self.draft.is_some()
    }

    pub(in crate::result_view) fn render(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let mut panel = div().flex().flex_col().gap_2();
        if let Some(draft) = &self.draft
        {
            panel = panel.child(draft.render(cx));
        }
        else if let Some(history) = &self.history
        {
            panel = panel.child(history.render(&self.back,cx));
        }
        else if self.notice.is_some()
        {
            panel = panel.child(control("comparison-report-back","비교로 돌아가기",72).track_focus(&self.back)
                .on_click(action(cx,|view,_| view.comparison.report.notice = None)));
        }
        else
        {
            return None;
        }
        if let Some((message, failed)) = &self.notice
        {
            let role = if *failed {Role::Alert} else {Role::Status};
            panel = panel.child(div().id("comparison-report-notice").accessibility_id("comparison-report-notice")
                .role(role).aria_label(message.clone()).child(message.clone()));
        }
        Some(panel)
    }
}

struct Draft
{
    specification: Value,
    revision: Uuid,
    stamp: String,
    command: Uuid,
    name: Input,
    reason: Input,
    preview: AnchoredControl,
    apply: AnchoredControl,
    review: Option<Review>,
}

impl Draft
{
    fn new(specification: Value, revision: Uuid, stamp: String, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Self
    {
        Self {specification,revision,stamp,command:Uuid::new_v4(),
            name:Input::new("comparison-report-name","보고서 이름",String::new(),70,scroll,window,cx),
            reason:Input::new("comparison-report-reason","비교 사유",String::new(),71,scroll,window,cx),
            preview:AnchoredControl::new(72,scroll,window,cx),apply:AnchoredControl::new(73,scroll,window,cx),review:None}
    }

    fn input(&self, cx: &App) -> Result<Value>
    {
        Ok(json!({"expected_revision":self.revision,"draft_time_utc":self.stamp,"operation":"compare_record",
            "parameters":{"name":self.name.value(cx)?,"reason":self.reason.value(cx)?,"comparison":self.specification}}))
    }

    fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let ready = self.review.as_ref().is_some_and(|review| review.candidate["can_apply"] == true);
        let mut panel = div().flex().flex_col().gap_2()
            .child(section_title("고정 비교 보고서"))
            .child(status("comparison-report-base",format!("작성 기준 개정 {}",self.revision)))
            .child(self.name.render()).child(self.reason.render())
            .child(div().flex().flex_wrap().gap_2()
                .child(control("comparison-report-preview","보고서 검토",72).track_focus(&self.preview.focus)
                    .anchor_scroll(Some(self.preview.anchor.clone())).on_click(cx.listener(preview)))
                .when(ready,|bar| bar.child(control("comparison-report-apply","검토한 보고서 적용",73)
                    .track_focus(&self.apply.focus).anchor_scroll(Some(self.apply.anchor.clone())).on_click(cx.listener(apply))))
                .child(control("comparison-report-cancel","비교로 돌아가기",74).on_click(cx.listener(cancel))));
        if let Some(review) = &self.review
        {
            let candidate = &review.candidate;
            let preview = &candidate["comparison_preview"];
            if ready
            {
                let points = array(&preview["points"]);
                panel = panel.child(status("comparison-report-preview-count",format!("복소 표본 {}개 · 비교 가능 {}개 · 계산 영수증 {}건",
                    integer(&preview["total"]),integer(&preview["comparable_points"]),array(&candidate["engine"]["executions"]).len())))
                    .child(status("comparison-report-preview-range",format!("검토 표본 1–{} / {}개",points.len().min(PAGE_SIZE),points.len())))
                    .child(report_points(&points[..points.len().min(PAGE_SIZE)], 0, &candidate["context_assessment"]));
            }
            panel = panel.children(array(&candidate["issues"]).iter().enumerate().map(|(index,issue)| {
                let id = format!("comparison-report-issue-{index}");
                let message = format!("{} {}",text(&issue["code"]),text(&issue["message"]));
                div().id(id.clone()).accessibility_id(id).role(Role::Alert).aria_label(message.clone()).child(message)
            }));
        }
        panel
    }
}

pub(in crate::result_view) fn prepare_button(view: &ReportView, cx: &mut Context<Workspace>) -> Stateful<Div>
{
    control("comparison-report-prepare","고정 비교 보고서 작성",101).track_focus(&view.prepare).on_click(cx.listener(begin))
}

fn begin(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.update_results(|view,project| {
        let specification = view.comparison.measurement_specification();
        let report = &mut view.comparison.report;
        let Some(stamp) = view.measurement.draft_time() else
        {
            report.notice = Some(("측정 기록 화면에서 원본을 다시 지정하십시오.".to_owned(),true));
            return Some(report.back.clone());
        };
        let draft = Draft::new(specification,project.head(),stamp.to_owned(),&scroll,window,cx);
        let handle = draft.name.handle(cx);
        reveal_focus(handle.clone(),draft.name.anchor.clone(),window,cx);
        report.draft = Some(draft);
        report.notice = None;
        Some(handle)
    }).flatten();
    focus(next,window,cx);
}

fn preview(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view,project| {
        let report = &mut view.comparison.report;
        let draft = report.draft.as_mut()?;
        draft.review = None;
        report.notice = None;
        match draft.input(cx).and_then(|input| project.preview_measurement_edit(&input).map(|candidate| Review {input,candidate}))
        {
            Ok(review) =>
            {
                let ready = review.candidate["can_apply"] == true;
                draft.review = Some(review);
                if ready
                {
                    let button = &draft.apply;
                    reveal_focus(button.focus.clone(),button.anchor.clone(),window,cx);
                    return Some(button.focus.clone());
                }
            }
            Err(error) => report.notice = Some((error.to_string(),true)),
        }
        None
    }).flatten();
    focus(next,window,cx);
}

fn apply(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.edit_results(|view,project| {
        let report = &mut view.comparison.report;
        let draft = report.draft.as_mut()?;
        let review = draft.review.as_ref()?;
        let outcome = (|| {
            if draft.input(cx)? != review.input
            {
                return Err(Error::Conflict("검토 후 비교 보고서 입력이 바뀌었습니다. 다시 검토하십시오."));
            }
            let hash = review.candidate["review_hash"].as_str().ok_or(Error::Conflict("비교 보고서의 검토 해시가 없습니다."))?;
            project.apply_measurement_review(&review.input,hash,draft.command)
        })();
        match outcome
        {
            Ok(reference) =>
            {
                report.draft = None;
                report.history = match History::new(project,reference,false,&scroll,window,cx)
                {
                    Ok(history) =>
                    {
                        report.notice = Some(("고정 비교 보고서를 편집 개정에 적용했습니다.".to_owned(),false));
                        Some(history)
                    }
                    Err(error) =>
                    {
                        report.notice = Some((error.to_string(),true));
                        None
                    }
                };
                scroll.set_offset(Default::default());
                Some(report.back.clone())
            }
            Err(error) =>
            {
                report.notice = Some((error.to_string(),true));
                draft.review = None;
                reveal_focus(draft.preview.focus.clone(),draft.preview.anchor.clone(),window,cx);
                Some(draft.preview.focus.clone())
            }
        }
    }).flatten();
    focus(next,window,cx);
}

fn cancel(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view,_| {
        let report = &mut view.comparison.report;
        report.draft = None;
        report.notice = None;
        report.prepare.clone()
    });
    focus(next,window,cx);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section
{
    Points,
    Conditions,
    Evidence,
}

struct History
{
    reference: Value,
    summary: Value,
    page: Value,
    section: Section,
    from_list: bool,
    previous: AnchoredControl,
    next: AnchoredControl,
}

impl History
{
    fn new(project: &Project, reference: Value, from_list: bool, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Result<Self>
    {
        let summary = section(project,&reference,"summary",0)?;
        let page = section(project,&reference,"points",0)?;
        Ok(Self {reference,summary,page,section:Section::Points,from_list,
            previous:AnchoredControl::new(79,scroll,window,cx),next:AnchoredControl::new(80,scroll,window,cx)})
    }

    fn render(&self, back: &FocusHandle, cx: &mut Context<Workspace>) -> Div
    {
        let back_label = if self.from_list {"측정 기록으로 돌아가기"} else {"비교로 돌아가기"};
        let mut panel = div().flex().flex_col().gap_2()
            .child(section_title("봉인된 비교 보고서"))
            .child(status("comparison-report-summary",format!("{} · 생성 개정 {}",text(&self.summary["name"]),text(&self.reference["revision_id"]))))
            .child(status("comparison-report-origin",format!("비교 사유 {}",text(&self.summary["input"]["reason"]))))
            .child(status("comparison-report-totals",format!("복소 표본 {}개 · 조건 {}행",
                integer(&self.summary["comparison"]["total"]),integer(&self.summary["comparison"]["condition_count"]))))
            .child(control("comparison-report-back",back_label,72).track_focus(back).on_click(cx.listener(back_to_list)))
            .child(div().flex().flex_wrap().gap_2().children([
                (Section::Points,"comparison-report-points","복소 표본"),
                (Section::Conditions,"comparison-report-conditions","당시 조건"),
                (Section::Evidence,"comparison-report-evidence","원본과 계산 영수증"),
            ].into_iter().enumerate().map(|(index,(choice,id,label))| {
                control(id,label,75 + index as isize).aria_selected(self.section == choice)
                    .when(self.section == choice,|button| button.bg(rgb(0xe5eefc)))
                    .on_click(cx.listener(move |workspace,_,window,cx| show_section(workspace,choice,0,None,window,cx)))
            })));
        if self.section == Section::Evidence
        {
            return panel.child(evidence(&self.summary));
        }
        let page = &self.page;
        let choice = self.section;
        let offset = integer(&page["offset"]);
        let total = integer(&page["total"]);
        let rows = array(&page["items"]);
        let next = page["next_offset"].as_u64();
        let start = if rows.is_empty() {0} else {offset + 1};
        panel = panel.child(status("comparison-report-range",format!("{start}–{} / {total}건",offset + rows.len())))
            .child(div().flex().gap_2()
                .when(offset > 0,|line| line.child(control("comparison-report-prev","이전 보고서 페이지",79)
                    .track_focus(&self.previous.focus).anchor_scroll(Some(self.previous.anchor.clone()))
                    .on_click(cx.listener(move |workspace,_,window,cx|
                        show_section(workspace,choice,offset.saturating_sub(PAGE_SIZE),Some(false),window,cx)))))
                .when_some(next,|line,next| line.child(control("comparison-report-next","다음 보고서 페이지",80)
                    .track_focus(&self.next.focus).anchor_scroll(Some(self.next.anchor.clone()))
                    .on_click(cx.listener(move |workspace,_,window,cx| show_section(workspace,choice,next as usize,Some(true),window,cx))))));
        if choice == Section::Conditions
        {
            return panel.child(conditions(rows));
        }
        panel.child(report_points(rows, offset, &self.summary["comparison"]["measurement_context"]))
    }
}

pub(super) fn list(items: &Value, cx: &mut Context<Workspace>) -> Div
{
    let rows = array(items);
    div().flex().flex_col().gap_2().when(!rows.is_empty(),|panel| panel
        .child(section_title("측정 비교 보고서"))
        .child(div().flex().flex_wrap().gap_2().children(rows.iter().enumerate().map(|(index,row)| {
            let reference = row["record_ref"].clone();
            source_button(format!("measurement-comparison-history-{index}"),format!("{} 보고서 열기",text(&row["name"])),100 + index,false)
                .on_click(cx.listener(move |workspace,_,window,cx| open(workspace,&reference,window,cx)))
        }))))
}

fn open(workspace: &mut Workspace, reference: &Value, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.update_results(|view,project| {
        let report = &mut view.comparison.report;
        if report.draft.is_some()
        {
            view.tab = Tab::Compare;
            return report.draft.as_ref().map(|draft| draft.name.handle(cx));
        }
        match History::new(project,reference.clone(),true,&scroll,window,cx)
        {
            Ok(history) =>
            {
                view.tab = Tab::Compare;
                view.measurement.notice = None;
                report.history = Some(history);
                report.notice = None;
                scroll.set_offset(Default::default());
                Some(report.back.clone())
            }
            Err(error) =>
            {
                view.measurement.notice = Some((error.to_string(),true));
                None
            }
        }
    }).flatten();
    focus(next,window,cx);
}

fn back_to_list(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view,project| {
        let report = &mut view.comparison.report;
        let history = report.history.take()?;
        report.notice = None;
        if history.from_list
        {
            view.tab = Tab::Measurement;
            view.measurement.open(project,view.scope);
            return None;
        }
        Some(report.prepare.clone())
    }).flatten();
    focus(next,window,cx);
}

fn show_section(workspace: &mut Workspace, choice: Section, offset: usize, forward: Option<bool>, window: &mut Window,
    cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view,project| {
        let report = &mut view.comparison.report;
        let history = report.history.as_mut()?;
        report.notice = None;
        let key = match choice
        {
            Section::Points => "points",
            Section::Conditions => "conditions",
            Section::Evidence =>
            {
                history.section = choice;
                return None;
            }
        };
        match section(project,&history.reference,key,offset)
        {
            Ok(page) =>
            {
                history.page = page;
                history.section = choice;
                forward.map(|forward| {
                    let button = if history.page["next_offset"].is_number() && (forward || offset == 0)
                    {
                        &history.next
                    }
                    else
                    {
                        &history.previous
                    };
                    (button.focus.clone(),button.anchor.clone())
                })
            }
            Err(error) =>
            {
                report.notice = Some((error.to_string(),true));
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
    let digest = reference["sha256"].as_str().ok_or(Error::Integrity("비교 보고서의 SHA-256이 없습니다."))?;
    let request = json!({"collection":"comparisons","section":section,"offset":offset,"limit":PAGE_SIZE});
    project.read_measurement_history(revision,id,digest,&request)
}

fn report_points(rows: &[Value], offset: usize, context: &Value) -> Div
{
    div().flex().flex_wrap().items_start().gap_3()
        .child(div().flex_1().min_w(px(320.)).child(points_table(rows, offset)))
        .when(context.is_object(), |panel| panel.child(comparison_conditions_panel()
            .child(section_title("측정 조건")).child(measurement_context(context))))
}

fn points_table(rows: &[Value], offset: usize) -> Stateful<Div>
{
    let rows = rows.iter().enumerate().map(|(index,row)| {
        let frequency = row["frequency_hz"].as_f64().map_or_else(|| "미정".to_owned(),|hz| format!("{:.9} GHz",hz / 1e9));
        let origins = &row["sample_origins"];
        let sides = format!("A {} · B {}",origin(&origins["left"]),origin(&origins["right"]));
        (format!("comparison-report-sample-{}",offset + index),vec![frequency,difference_text(&row["difference_ri"]),
            sides,text(&row["reason"]).to_owned()])
    }).collect();
    table("comparison-report-samples","고정 복소 차이", &["주파수","차이 B−A","표본 출처","비교 상태"],rows)
}

fn evidence(summary: &Value) -> Div
{
    let comparison = &summary["input"]["comparison"];
    let executions = array(&summary["executions"]);
    let mut panel = div().flex().flex_col().gap_2()
        .child(status("comparison-report-digest",format!("보고서 SHA-256 {}",text(&summary["record_ref"]["sha256"]))))
        .child(status("comparison-report-source-revision",format!("작성 기준 개정 {}",text(&summary["source_revision"]))));
    for (side,label) in [("left","기준 A"),("right","비교 B")]
    {
        let selected = &comparison[side];
        let record = &selected["record"];
        let source = &selected["source"];
        let id = source["dataset_id"].as_str().or(source["artifact_id"].as_str()).unwrap_or("미정");
        panel = panel.child(status(format!("comparison-report-{side}-source"),
            format!("{label} 원본 {id} · SHA-256 {}",text(&selected["pin"]["dataset_sha256"]))))
            .when(!record.is_null(),|panel| panel.child(status(format!("comparison-report-{side}-record"),format!(
                "{label} 기록 {} · 생성 개정 {} · SHA-256 {}",text(&record["id"]),text(&record["revision_id"]),text(&record["sha256"])))));
    }
    let rows = executions.iter().enumerate().map(|(index,execution)| {
        (format!("comparison-report-receipt-{index}"),vec![(index + 1).to_string(),text(&execution["input_sha256"]).to_owned(),
            text(&execution["result_hash"]).to_owned(),text(&execution["identity_hash"]).to_owned()])
    }).collect();
    panel.child(table("comparison-report-receipts","비교 계산 영수증",&["페이지","입력 SHA-256","결과 SHA-256","엔진 식별자"],rows))
        .child(status("comparison-report-physical","제출 조건 비교 · 불확도 전파와 독립 실측 판정 미수행".to_owned()))
}

fn origin(value: &Value) -> &str
{
    match value.as_str()
    {
        Some("interpolated") => "보간",
        Some("missing") | None => "부재",
        Some("computed") | Some("calculated") => "계산",
        Some("imported") => "가져온 표본",
        Some("measured") => "측정",
        Some("native") | Some("exact") | Some("original") => "원래 표본",
        Some(value) => value,
    }
}

fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or("미정")
}

fn integer(value: &Value) -> usize
{
    value.as_u64().unwrap_or_default() as usize
}
