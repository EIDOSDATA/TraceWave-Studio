//! @brief 고정 측정 비교 보고서를 검토하고 최초 생성 개정의 봉인 내용을 표시한다.

use gpui::{App, Context, Div, FocusHandle, Role, ScrollHandle, Stateful, Window, div, prelude::*};
use serde_json::{Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

use super::editor::{AnchoredControl, Input, Review, focus, reveal_focus};
use super::{array, identity, status, table};
use crate::result_view::comparison::{comparison_conditions_panel, conditions, difference_text, measurement_context};
use crate::result_view::Tab;
use crate::workspace::{Workspace, control, section_title};
use super::{confirmation::Confirmation, navigation::{Navigation, trigger}};

mod history;
mod samples;

use history::History;
use samples::{integer, report_points, text};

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
                .on_click(cx.listener(|workspace, _, window, cx|
                {
                    let next = workspace.update_results(|view, _|
                    {
                        view.comparison.report.notice = None;
                        view.comparison.report.prepare.clone()
                    });
                    focus(next, window, cx);
                })));
        }
        else
        {
            return None;
        }
        if let Some((message, failed)) = &self.notice
        {
            let role = if *failed
            {
                Role::Alert
            }
            else
            {
                Role::Status
            };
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
    confirmation: Confirmation,
    _changes: [gpui::Subscription; 2],
}

impl Draft
{
    fn new(specification: Value, revision: Uuid, stamp: String, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Self
    {
        let name = Input::new("comparison-report-name", "보고서 이름", String::new(), 70, scroll, window, cx);
        let reason = Input::new("comparison-report-reason", "비교 사유", String::new(), 71, scroll, window, cx);
        let changes = [&name, &reason].map(|field| field.observe_change(cx, invalidate_review));
        Self
        {
            specification, revision, stamp, command: Uuid::new_v4(), name, reason, _changes: changes,
            preview: AnchoredControl::new(72, scroll, window, cx), apply: AnchoredControl::new(73, scroll, window, cx),
            review: None, confirmation: Confirmation::new(74, window, cx),
        }
    }

    fn composing(&self, cx: &App) -> Option<FocusHandle>
    {
        [&self.name, &self.reason].into_iter().find(|input| input.value(cx).is_err()).map(|input| input.handle(cx))
    }

    fn input(&self, cx: &App) -> Result<Value>
    {
        Ok(json!({"expected_revision":self.revision,"draft_time_utc":self.stamp,"operation":"compare_record",
            "parameters":{"name":self.name.value(cx)?,"reason":self.reason.value(cx)?,"comparison":self.specification}}))
    }

    fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        if self.confirmation.visible
        {
            return self.confirmation.render(["comparison-report-discard-question", "comparison-report-keep", "comparison-report-discard"],
                "입력한 보고서 이름과 비교 사유를 버리시겠습니까?", [keep, discard], cx);
        }
        let ready = self.review.as_ref().is_some_and(|review| checked(review, self.input(cx).ok().as_ref()));
        let mut row = div().flex().flex_wrap().gap_2().child(trigger(
            control("comparison-report-preview", "보고서 검토", 72).track_focus(&self.preview.focus)
                .anchor_scroll(Some(self.preview.anchor.clone())), cx, preview));
        if ready
        {
            row = row.child(trigger(control("comparison-report-apply", "검토한 보고서 적용", 73)
                .track_focus(&self.apply.focus).anchor_scroll(Some(self.apply.anchor.clone())), cx, apply));
        }
        let cancel = trigger(control("comparison-report-cancel", "비교로 돌아가기", 74), cx, cancel);
        let mut panel = div().flex().flex_col().gap_2()
            .child(section_title("고정 비교 보고서"))
            .child(status("comparison-report-base", format!("작성 기준 개정 {}", self.revision)))
            .child(self.name.render()).child(self.reason.render())
            .child(row.child(self.confirmation.cancel.track(cancel)));
        if let Some(review) = &self.review
        {
            let candidate = &review.candidate;
            let preview = &candidate["comparison_preview"];
            if ready
            {
                let (points, range) = samples::preview_page(preview);
                panel = panel.child(status("comparison-report-preview-count",format!("복소 표본 {}개 · 비교 가능 {}개 · 계산 영수증 {}건",
                    integer(&preview["total"]),integer(&preview["comparable_points"]),array(&candidate["engine"]["executions"]).len())))
                    .child(status("comparison-report-preview-range", range))
                    .child(report_points(points, 0, &candidate["context_assessment"]));
            }
            panel = panel.children(array(&candidate["issues"]).iter().enumerate().map(|(index,issue)|
            {
                let id = format!("comparison-report-issue-{index}");
                let message = format!("{} {}",text(&issue["code"]),text(&issue["message"]));
                div().id(id.clone()).accessibility_id(id).role(Role::Alert).aria_label(message.clone()).child(message)
            }));
        }
        panel
    }
}

pub(in crate::result_view) fn prepare_button(view: &ReportView, generation: Uuid, cx: &mut Context<Workspace>) -> Stateful<Div>
{
    trigger(control("comparison-report-prepare","고정 비교 보고서 작성",101).track_focus(&view.prepare), cx, move |workspace, window, cx|
    {
        begin(workspace, generation, window, cx);
    })
}

fn begin(workspace: &mut Workspace, generation: Uuid, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.update_results(|view,project|
    {
        if view.tab != Tab::Compare || !view.comparison.permits_action(generation)
        {
            return None;
        }
        if view.has_edit_draft()
        {
            return view.comparison.report.draft.as_ref().map(|draft| draft.name.handle(cx));
        }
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

fn preview(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view,project|
    {
        let report = &mut view.comparison.report;
        let draft = report.draft.as_mut()?;
        if let Some(handle) = draft.composing(cx)
        {
            return Some(handle);
        }
        draft.review = None;
        report.notice = None;
        match draft.input(cx).and_then(|input| project.preview_measurement_edit(&input).map(|candidate| Review {input,candidate}))
        {
            Ok(review) =>
            {
                let ready = checked(&review, Some(&review.input));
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
        Some(draft.preview.focus.clone())
    }).flatten();
    focus(next,window,cx);
}

fn apply(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.edit_results(|view,project|
    {
        let report = &mut view.comparison.report;
        let draft = report.draft.as_mut()?;
        let review = draft.review.as_ref()?;
        let outcome = (||
        {
            if draft.confirmation.visible || !checked(review, Some(&draft.input(cx)?))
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

/// @brief 검토한 원본과 입력이 같은 경우에만 적용 버튼을 표시한다.
fn checked(review: &Review, current: Option<&Value>) -> bool
{
    current == Some(&review.input) && review.candidate["can_apply"] == true
        && review.candidate["review_hash"].is_string()
}

/// @brief 검토 뒤 사유나 이름을 다시 입력하면 이전 적용 요청을 무효화한다.
fn invalidate_review(workspace: &mut Workspace, cx: &mut Context<Workspace>)
{
    workspace.update_results(|view, _|
    {
        let report = &mut view.comparison.report;
        if let Some(draft) = &mut report.draft
            && draft.review.as_ref().is_some_and(|review| draft.input(cx).ok().as_ref() != Some(&review.input))
        {
            draft.review = None;
            let error = Error::Conflict("검토 후 비교 보고서 입력이 바뀌었습니다. 다시 검토하십시오.");
            report.notice = Some((error.to_string(), true));
        }
    });
    cx.notify();
}

fn cancel(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view, _|
    {
        let draft = view.comparison.report.draft.as_mut()?;
        if let Some(handle) = draft.composing(cx)
        {
            return Some(handle);
        }
        if [&draft.name, &draft.reason].iter().any(|field| field.value(cx).is_ok_and(|value| !value.is_empty()))
        {
            draft.confirmation.visible = true;
            return Some(draft.confirmation.keep.handle());
        }
        None
    }).flatten();
    if next.is_some()
    {
        focus(next, window, cx);
    }
    else
    {
        discard(workspace, window, cx);
    }
}

fn keep(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view, _|
    {
        let draft = view.comparison.report.draft.as_mut()?;
        draft.confirmation.visible = false;
        Some(draft.confirmation.cancel.handle())
    }).flatten();
    focus(next, window, cx);
}

fn discard(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view,_|
    {
        let report = &mut view.comparison.report;
        report.draft = None;
        report.notice = None;
        report.prepare.clone()
    });
    focus(next,window,cx);
}


/// @brief 생성 개정과 고정된 SHA-256을 함께 사용해 열 목록을 만든다.
pub(super) fn list(items: &Value, navigation: &Navigation, cx: &mut Context<Workspace>) -> Div
{
    history::list(items, navigation, cx)
}

#[cfg(test)]
mod tests
{
    use super::{Review, checked};
    use serde_json::{Value, json};

    /// @brief 이름과 사유뿐 아니라 고정한 측정 개정 또는 포트 대응이 바뀌면 기존 검토를 쓰지 않는다.
    #[test]
    fn report_requires_the_reviewed_pins_and_inputs()
    {
        let mut review = Review
        {
            input: json!({"name":"교정 대조", "reason":"원래 자료", "comparison":{"right_port_order":[1,0],
                "left":{"record":{"revision_id":"R1", "sha256":"immutable"}}}}),
            candidate: json!({"can_apply":true, "review_hash":"reviewed"}),
        };
        assert!(checked(&review, Some(&review.input)));
        assert!(!checked(&review, None));
        for path in ["/name", "/reason", "/comparison/right_port_order", "/comparison/left/record/revision_id",
            "/comparison/left/record/sha256"]
        {
            let mut changed = review.input.clone();
            *changed.pointer_mut(path).unwrap() = Value::Null;
            assert!(!checked(&review, Some(&changed)));
        }
        review.candidate["review_hash"] = Value::Null;
        assert!(!checked(&review, Some(&review.input)));
    }
}
