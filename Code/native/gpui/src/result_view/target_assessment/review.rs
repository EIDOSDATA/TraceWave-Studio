//! @brief 현재 목표와 선택한 복소 원본을 명시적으로 검토하고 새 평가를 게시한다.

use gpui::{AccessibleAction, App, Context, Div, Role, ScrollHandle, Stateful, Subscription, Window, div, prelude::*, rgb};
use std::rc::Rc;
use serde_json::{Value, json};
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

use super::{array, criterion_table, estimated_span, frequency_unit, number, quantity, sample_cells, status, table_with_spans, text};
use crate::result_view::measurement::editor::{AnchoredControl, Input, Review, focus, reveal_focus};
use crate::result_view::network::{impedance, sample_state, scalar};
use crate::result_view::{Scope, Tab, workbench::command};
use crate::workspace::{FocusTarget, Workspace, control, named_control, section_title};

pub(super) struct Draft
{
    source: DraftSource,
    name: Input,
    check: AnchoredControl,
    apply: AnchoredControl,
    review: Option<Review>,
    command: Uuid,
    _changes: Vec<Subscription>,
}

enum DraftSource
{
    Assessment(AssessmentDraft),
    Solver {detail:Value,revision:Uuid},
}

struct AssessmentDraft
{
    form: Value,
    target: Option<usize>,
    port: Option<usize>,
    plane: Input,
    reevaluation: bool,
}

/// @brief 검토한 입력과 확정한 현재 값이 모두 일치할 때만 적용할 수 있다.
pub(super) fn current_review(checked: &Value, edited: Result<Value>) -> bool
{
    edited.is_ok_and(|input| input == *checked)
}

impl Draft
{
    fn new(form: Value, previous: Option<&Value>, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let empty = Value::Null;
        let prior = previous.unwrap_or(&empty);
        let targets = array(&form["targets"]);
        let target = targets.iter().position(|target| target["id"] == prior["target_id"])
            .or_else(|| (previous.is_none() && targets.len() == 1).then_some(0));
        let ports = array(&form["descriptor"]["port_ids"]);
        let port = ports.iter().position(|port| *port == prior["context"]["port_id"])
            .or_else(|| (previous.is_none() && ports.len() == 1).then_some(0));
        let plane = prior["context"]["reference_plane"].as_str().unwrap_or_default().to_owned();
        let source = DraftSource::Assessment(AssessmentDraft {form,target,port,reevaluation:previous.is_some(),
            plane:Input::new("target-assessment-plane","개별 평가 기준면",plane,79,scroll,window,cx)});
        let name = Input::new("target-assessment-name","평가 이름",String::new(),75,scroll,window,cx);
        Self::with_source(source,name,scroll,window,cx)
    }

    fn with_source(source: DraftSource, name: Input, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let mut changes = vec![name.observe_change(cx, |_, cx| cx.notify())];
        if let DraftSource::Assessment(draft) = &source
        {
            changes.push(draft.plane.observe_change(cx, |_, cx| cx.notify()));
        }
        Self
        {
            source, name, review: None, command: Uuid::new_v4(),
            check: AnchoredControl::new(80, scroll, window, cx),
            apply: AnchoredControl::new(81, scroll, window, cx),
            _changes: changes,
        }
    }

    fn input(&self, cx: &App) -> Result<Value>
    {
        let name = self.name.value(cx)?;
        match &self.source
        {
            DraftSource::Assessment(draft) => draft.input(name,cx),
            DraftSource::Solver {detail,revision} => Ok(json!({"expected_revision":revision,"operation":"solver","parameters":{
                "name":name,"artifact_id":detail["source"]["artifact_id"]}})),
        }
    }

    fn publish(&self, project: &mut Project, review: &Review, cx: &App) -> Result<(Value,Option<Uuid>)>
    {
        if self.input(cx)? != review.input
        {
            return Err(Error::Conflict("검토 후 입력이 바뀌었습니다. 다시 검토하십시오."));
        }
        let digest = review.candidate["review_hash"].as_str().ok_or(Error::Conflict("적용할 검토 해시가 없습니다."))?;
        match &self.source
        {
            DraftSource::Assessment(draft) =>
            {
                let accepted = project.apply_network_assessment_review(&review.input,digest,self.command)?;
                let source = json!({"kind":"network","dataset_id":draft.form["dataset_id"],
                    "revision_id":accepted["revision_id"],"snapshot_id":null});
                let id = serde_json::from_value(accepted["assessment_id"].clone())?;
                Ok((source,Some(id)))
            }
            DraftSource::Solver {..} =>
            {
                let source = project.apply_solver_projection_review(&review.input,digest,self.command)?;
                Ok((source,None))
            }
        }
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let current = self.review.as_ref().filter(|review| current_review(&review.input, self.input(cx)));
        let ready = current.is_some_and(|review| review.candidate["can_apply"] == true);
        let (title, open, accept, cancel_label) = match &self.source
        {
            DraftSource::Assessment(draft) =>
            {
                let title = if draft.reevaluation {"고정 결과 재평가"} else {"새 목표 평가"};
                (title,"평가 후보 검토","검토한 평가 적용","평가 작성 취소")
            }
            DraftSource::Solver {..} => ("완료 해석 복소 자료 등록","해석 자료 검토","검토한 자료 등록","등록 작성 취소"),
        };
        let mut panel = div().flex().flex_col().gap_2().child(section_title(title)).child(self.name.render());
        match &self.source
        {
            DraftSource::Assessment(draft) => panel = panel.child(draft.fields(cx)),
            DraftSource::Solver {detail,revision} =>
            {
                panel = panel.child(status("target-solver-projection-source",format!("{} · 계산 입력 개정 {}",
                    text(&detail["label"]),text(&detail["source_revision"]["id"]))))
                    .child(status("target-solver-projection-revision",format!("등록 기준 개정 {revision}")))
                    .child(status("target-solver-projection-hash",format!("원래 복소 자료 SHA-256 {}",text(&detail["pin"]["dataset_sha256"]))));
            }
        }
        let check = control("target-assessment-preview", open, 80).track_focus(&self.check.focus)
            .anchor_scroll(Some(self.check.anchor.clone()));
        let mut actions = div().flex().flex_wrap().gap_2().child(editor_command(check, cx, preview));
        if ready
        {
            let button = control("target-assessment-apply", accept, 81).track_focus(&self.apply.focus)
                .anchor_scroll(Some(self.apply.anchor.clone()));
            actions = actions.child(editor_command(button, cx, apply));
        }
        let close = control("target-assessment-cancel", cancel_label, 82);
        panel = panel.child(actions.child(editor_command(close, cx, cancel)));
        if let Some(review) = current
        {
            panel = panel.child(candidate(&review.candidate));
        }
        else if self.review.is_some()
        {
            panel = panel.child(status("target-assessment-recheck", "입력이 바뀌었습니다. 다시 검토하십시오.".to_owned())
                .p_2().text_color(rgb(0x85450b)).bg(rgb(0xfff6e6)));
        }
        panel
    }
}

impl AssessmentDraft
{
    fn input(&self, name: &str, cx: &App) -> Result<Value>
    {
        let target = self.target.ok_or(Error::Schema("현재 평가할 목표를 선택하십시오."))?;
        let port = self.port.ok_or(Error::Schema("자료의 평가 포트를 선택하십시오."))?;
        let target = &self.form["targets"][target];
        let plane = if let Some(plane) = target["reference_plane"].as_str()
        {
            Some(plane)
        }
        else
        {
            let typed = self.plane.value(cx)?;
            (!typed.is_empty()).then_some(typed)
        };
        Ok(json!({"expected_revision":self.form["expected_revision"],"operation":"evaluate","parameters":{
            "name":name,"dataset_id":self.form["dataset_id"],"target_id":target["id"],
            "context":{"port_id":self.form["descriptor"]["port_ids"][port],"target_port_id":target["port_id"],
                "reference_plane":plane,"frequency_policy":"exact_only"},
        }}))
    }

    fn fields(&self, cx: &mut Context<Workspace>) -> Div
    {
        let targets = array(&self.form["targets"]);
        let descriptor = &self.form["descriptor"];
        let ports = array(&descriptor["port_ids"]);
        let mut panel = div().flex().flex_col().gap_2()
            .child(status("target-assessment-draft-source",format!("자료 {} · 평가 기준 개정 {}",
                text(&self.form["name"]),text(&self.form["expected_revision"]))))
            .child(section_title("현재 목표"))
            .child(div().flex().flex_wrap().gap_2().children(targets.iter().enumerate().map(|(index,target)| {
                let name = text(&target["name"]);
                let button = named_control(format!("target-assessment-draft-target-{index}"), name.to_owned(), 76)
                    .when(self.target == Some(index), |button|
                    {
                        button.bg(rgb(0xe7f1ff)).aria_label(format!("{name} · 선택됨"))
                    });
                command(button, cx, move |view, _|
                {
                    if let Some(Draft { source: DraftSource::Assessment(draft), review, .. }) = view.target_assessment.draft.as_mut()
                    {
                        draft.target = Some(index);
                        *review = None;
                    }
                    None
                })
            })))
            .child(section_title("자료 포트"))
            .child(div().flex().flex_wrap().gap_2().children(ports.iter().enumerate().map(|(index,_)| {
                let name = descriptor["port_names"][index].as_str().unwrap_or("포트");
                let plane = text(&descriptor["reference_planes"][index]);
                let reference = impedance(&descriptor["z0_ohm"][index]);
                let label = format!("{}번 {name} · {plane} · {reference}",index + 1);
                let button = named_control(format!("target-assessment-draft-port-{index}"), label.clone(), 77)
                    .when(self.port == Some(index), |button|
                    {
                        button.bg(rgb(0xe7f1ff)).aria_label(format!("{label} · 선택됨"))
                    });
                command(button, cx, move |view, _|
                {
                    if let Some(Draft { source: DraftSource::Assessment(draft), review, .. }) = view.target_assessment.draft.as_mut()
                    {
                        draft.port = Some(index);
                        *review = None;
                    }
                    None
                })
            })));
        if let Some(index) = self.target
        {
            let target = &targets[index];
            let reference = quantity(&target["reference_impedance"]["value_si"],&json!("Ω"));
            panel = panel.child(status("target-assessment-draft-target-revision",format!("목표 개정 {} · 기준 임피던스 {reference}",
                text(&target["revision_id"]))));
            if let Some(plane) = target["reference_plane"].as_str()
            {
                panel = panel.child(status("target-assessment-draft-fixed-plane",format!("목표 기준면 {plane}")));
            }
            else
            {
                panel = panel.child(self.plane.render());
            }
        }
        panel
    }
}

/// @brief 화면 밖의 접근성 명령도 현재 입력과 봉인을 확인하는 동작을 공유한다.
fn editor_command(
    button: Stateful<Div>, cx: &mut Context<Workspace>,
    invoke: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> Stateful<Div>
{
    let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx| invoke(workspace, window, cx)));
    let click = activate.clone();
    button.on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
}

/// @brief 재평가와 새 평가의 복귀 위치를 구분한다.
pub(super) fn buttons(
    launch: &FocusTarget, reevaluate: &FocusTarget, prior: bool, cx: &mut Context<Workspace>,
) -> Div
{
    let create = editor_command(control("target-assessment-new", "새 평가", 71), cx, |view, window, cx|
    {
        begin(view, false, window, cx);
    });
    let mut actions = div().flex().flex_wrap().gap_2().child(launch.track(create));
    if prior
    {
        let button = editor_command(control("target-assessment-reevaluate", "재평가", 72), cx, |view, window, cx|
        {
            begin(view, true, window, cx);
        });
        actions = actions.child(reevaluate.track(button));
    }
    actions
}

pub(super) fn solver_button(launch: &FocusTarget, cx: &mut Context<Workspace>) -> Div
{
    let button = control("target-solver-projection-new", "해석 복소 자료 등록", 71);
    launch.track(editor_command(button, cx, begin_solver))
}

fn begin_solver(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.update_results(|view,project| {
        let detail = view.detail.clone();
        let name = Input::new("target-solver-projection-name","해석 자료 이름",String::new(),75,&scroll,window,cx);
        let draft = Draft::with_source(DraftSource::Solver {detail,revision:project.head()},name,&scroll,window,cx);
        let handle = draft.name.handle(cx);
        reveal_focus(handle.clone(),draft.name.anchor.clone(),window,cx);
        let assessment = &mut view.target_assessment;
        assessment.error = None;
        assessment.notice = None;
        assessment.draft = Some(draft);
        handle
    });
    focus(next,window,cx);
}

fn begin(workspace: &mut Workspace, reevaluation: bool, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.update_results(|view,project| {
        let assessment = &mut view.target_assessment;
        if reevaluation && !assessment.summary.is_object()
        {
            return None;
        }
        assessment.pending = None;
        assessment.error = None;
        assessment.notice = None;
        let form = match project.network_assessment_form(&view.detail["source"],&view.detail["pin"])
        {
            Ok(form) => form,
            Err(error) =>
            {
                assessment.error = Some(error.to_string());
                return None;
            }
        };
        if array(&form["targets"]).is_empty()
        {
            assessment.error = Some("현재 개정에 평가할 목표가 없습니다.".to_owned());
            return None;
        }
        let prior = reevaluation.then_some(&assessment.summary["assessment"]);
        let draft = Draft::new(form,prior,&scroll,window,cx);
        let handle = draft.name.handle(cx);
        reveal_focus(handle.clone(),draft.name.anchor.clone(),window,cx);
        assessment.draft = Some(draft);
        Some(handle)
    }).flatten();
    focus(next,window,cx);
}

fn preview(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view,project| {
        let assessment = &mut view.target_assessment;
        let draft = assessment.draft.as_mut()?;
        assessment.error = None;
        draft.review = None;
        match draft.input(cx).and_then(|input| project.preview_network_edit(&input).map(|candidate| Review {input,candidate}))
        {
            Ok(review) =>
            {
                let ready = review.candidate["can_apply"] == true;
                draft.review = Some(review);
                if ready
                {
                    let handle = draft.apply.focus.clone();
                    reveal_focus(handle.clone(),draft.apply.anchor.clone(),window,cx);
                    return Some(handle);
                }
            }
            Err(error) => assessment.error = Some(error.to_string()),
        }
        None
    }).flatten();
    focus(next,window,cx);
}

fn apply(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|view,project| {
        let assessment = &mut view.target_assessment;
        let draft = assessment.draft.as_mut()?;
        let reviewed = draft.review.as_ref()?;
        let outcome = draft.publish(project,reviewed,cx);
        match outcome
        {
            Ok((source,id)) =>
            {
                assessment.draft = None;
                view.tab = Tab::Targets;
                view.open_scope(project,Scope::Current);
                view.select(project,source);
                let assessment = &mut view.target_assessment;
                if let Some(id) = id
                {
                    assessment.open(project,&view.detail,id);
                    if assessment.error.is_none()
                    {
                        assessment.notice = Some("검토한 목표 평가를 새 편집 개정에 적용했습니다.".to_owned());
                    }
                }
                else if view.error.is_none()
                {
                    assessment.notice = Some("완료 해석의 고정 복소 자료를 등록했습니다.".to_owned());
                }
                Some((assessment.focus_after_read(), true))
            }
            Err(error) =>
            {
                assessment.error = Some(error.to_string());
                draft.review = None;
                let handle = draft.check.focus.clone();
                reveal_focus(handle.clone(),draft.check.anchor.clone(),window,cx);
                Some((handle,false))
            }
        }
    }).flatten();
    if let Some((handle,applied)) = next
    {
        if applied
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

fn cancel(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view,_| {
        let assessment = &mut view.target_assessment;
        let draft = assessment.draft.as_ref()?;
        if draft.name.value(cx).is_err()
        {
            return Some(draft.name.handle(cx));
        }
        let reevaluation = if let DraftSource::Assessment(form) = &draft.source
        {
            if form.plane.value(cx).is_err()
            {
                return Some(form.plane.handle(cx));
            }
            form.reevaluation
        }
        else
        {
            false
        };
        assessment.draft = None;
        assessment.error = None;
        if reevaluation && assessment.summary.is_object()
        {
            return Some(assessment.reevaluate.handle());
        }
        Some(assessment.launch.handle())
    }).flatten();
    focus(next,window,cx);
}

fn candidate(candidate: &Value) -> Div
{
    let mut panel = div().flex().flex_col().gap_2();
    if candidate["can_apply"] == true && candidate["operation"] == "solver"
    {
        panel = panel.child(projection(candidate));
    }
    else if candidate["can_apply"] == true
    {
        let report = &candidate["assessment"];
        let criteria = array(&report["criteria"]);
        let (scale,unit) = frequency_unit(&report["frequency_max_hz"]);
        panel = panel.child(criterion_table("검토한 목표 판정",criteria));
        panel = panel.children(criteria.iter().filter_map(|criterion| estimated_span(criterion,scale,unit))
            .map(|message| status("target-assessment-preview-span",message)));
        if let Some(first) = criteria.first()
        {
            let points = array(&first["points_preview"]);
            let rows = points.iter().enumerate().map(|(index,point)| {
                (format!("target-assessment-preview-point-{index}"),sample_cells(point,scale,unit,&first["limit"]["unit"]))
            }).collect();
            panel = panel.child(status("target-assessment-preview-count",format!("표본 {1}개 중 {0}개 검토",points.len(),number(&first["point_count"]))))
                .child(table_with_spans("target-assessment-preview-samples","첫 목표 기준의 검토 표본",
                    &["주파수","값","판정","이유"],&[2,2,2,4],rows));
        }
    }
    panel.children(array(&candidate["issues"]).iter().enumerate().map(|(index,issue)| {
        let id = format!("target-assessment-issue-{index}");
        let message = format!("{} {}",text(&issue["code"]),text(&issue["message"]));
        div().id(id.clone()).accessibility_id(id).role(Role::Alert).aria_label(message.clone()).child(message)
    }))
}

fn projection(candidate: &Value) -> Div
{
    let page = &candidate["page"];
    let descriptor = &candidate["descriptor"];
    let ports = array(&descriptor["port_ids"]).len();
    let rows = array(&page["samples"]).iter().take(8).enumerate().map(|(index,row)| {
        let hz = row["frequency_hz"].as_f64().map_or_else(|| "미정".to_owned(),|hz| format!("{} GHz",scalar(hz / 1e9)));
        let ri = match (row["real"].as_f64(),row["imag"].as_f64())
        {
            (Some(real),Some(imaginary)) => format!("{real:.8e} {imaginary:+.8e}j"),
            _ => "미정".to_owned(),
        };
        (format!("target-solver-projection-sample-{index}"),vec![hz,ri,sample_state(&row["status"]).to_owned()])
    }).collect::<Vec<_>>();
    let first = rows.len();
    div().flex().flex_col().gap_2()
        .child(status("target-solver-projection-preview-count",format!("{ports}포트 · 전체 복소 표본 {}개",number(&page["total"]))))
        .child(status("target-solver-projection-preview-range",format!("첫 채널 검토 표본 {first}개")))
        .child(table_with_spans("target-solver-projection-samples","완료 해석의 검토 복소 표본",
            &["주파수","복소 표본","상태"],&[2,3,2],rows))
}
