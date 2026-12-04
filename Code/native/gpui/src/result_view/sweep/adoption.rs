//! @brief 편집 사본의 필수 입력과 봉인 후보의 읽기 전용 전후 검토를 연결한다.

mod scene;

use gpui::{App, ClickEvent, Context, Div, Role, ScrollHandle, Subscription, Window, div, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::{Project, Result};
use uuid::Uuid;

use super::super::{action, array, status, table};
use crate::result_view::measurement::editor::{AnchoredControl, Input, Review, focus, reveal_focus};
use crate::workspace::{Workspace, control, section_title};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page
{
    Copy,
    Candidate,
    Source,
}

pub(super) struct Draft
{
    context: Value,
    name: Input,
    path: Input,
    reason: Input,
    candidate_tab: AnchoredControl,
    check: AnchoredControl,
    page: Page,
    review: Option<Review>,
    review_stale: bool,
    notice: Option<String>,
    show_before: bool,
    show_evidence: bool,
    confirm_discard: bool,
    _inputs: [Subscription;3],
}

impl Draft
{
    fn new(context: Value, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let defaults = &context["defaults"];
        let name = Input::new("sweep-adoption-name","새 프로젝트 이름",text(&defaults["name"]).to_owned(),54,scroll,window,cx);
        let path = Input::new("sweep-adoption-path","새 프로젝트 경로",text(&defaults["path"]).to_owned(),55,scroll,window,cx);
        let reason = Input::new("sweep-adoption-reason","채택 사유",text(&defaults["reason"]).to_owned(),56,scroll,window,cx);
        let inputs = [&name,&path,&reason].map(|field| field.observe_change(cx, input_changed));
        Self {context,name,path,reason,candidate_tab:AnchoredControl::new(52,scroll,window,cx),
            check:AnchoredControl::new(57,scroll,window,cx),page:Page::Copy,review:None,review_stale:false,notice:None,
            show_before:false,show_evidence:false,confirm_discard:false,_inputs:inputs}
    }

    fn input(&self, cx: &App) -> Result<Value>
    {
        Ok(json!({"expected_revision":self.context["revision_id"],"study_id":self.context["study_id"],"index":self.context["index"],
            "definition_hash":self.context["definition_hash"],"source_pin":self.context["source_pin"],
            "name":self.name.value(cx)?,"path":self.path.value(cx)?,"reason":self.reason.value(cx)?}))
    }

    fn active_review(&self, cx: &App) -> Option<&Value>
    {
        let review = self.review.as_ref()?;
        (!self.review_stale && self.input(cx).is_ok_and(|input| input == review.input)).then_some(&review.candidate)
    }

    fn can_review(&self, cx: &App) -> bool
    {
        self.context["eligibility"]["can_select"] == true
            && self.input(cx).is_ok_and(|data| ["name","path","reason"].iter().all(|field| !text(&data[*field]).trim().is_empty()))
    }

    fn changed(&self, cx: &App) -> bool
    {
        let defaults = &self.context["defaults"];
        !self.input(cx).is_ok_and(|data| ["name","path","reason"].iter().all(|field| data[*field] == defaults[*field]))
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let navigation = [("sweep-adoption-tab-copy","새 작업 사본",Page::Copy),("sweep-adoption-tab-candidate","후보 검토",Page::Candidate),
            ("sweep-adoption-tab-source","출처와 조건",Page::Source)];
        let current = self.active_review(cx);
        let page = match self.page
        {
            Page::Copy => self.copy_form(),
            Page::Candidate => self.candidate(current,cx),
            Page::Source => self.source(current,cx),
        };
        div().w_full().flex().flex_col().gap_3()
            .child(div().id("sweep-adoption-dialog").accessibility_id("sweep-adoption-dialog").role(Role::Dialog)
                .aria_label("후보 채택과 새 작업 사본").flex().flex_col().gap_3().p_3()
                .border_1().border_color(rgb(0x8298aa)).rounded(px(4.))
                .child(section_title("후보 채택과 새 작업 사본"))
                .child(status("sweep-adoption-title",text(&self.context["label"]).to_owned()))
                .child(div().flex().flex_wrap().gap_2().children(navigation.into_iter().enumerate().map(|(index,(id,title,page))| {
                    control(id,title,51+index as isize).aria_selected(page == self.page)
                        .when(page == Page::Candidate, |button| button.track_focus(&self.candidate_tab.focus)
                            .anchor_scroll(Some(self.candidate_tab.anchor.clone())))
                        .when(page == self.page, |button| button.bg(rgb(0xe5eefc)))
                        .on_click(action(cx,move |view,_| {
                            if let Some(draft) = &mut view.sweep.adoption
                            {
                                draft.page = page;
                            }
                        }))
                })))
                .when_some(self.notice.as_deref(), |panel, message| panel.child(alert("sweep-adoption-notice",message.to_owned())))
                .when(self.review.is_some() && current.is_none(), |panel| {
                    panel.child(alert("sweep-adoption-stale","입력이 바뀌었습니다. 현재 입력으로 다시 검토하십시오.".to_owned()))
                })
                .children(diagnostics(&self.context["eligibility"]["issues"],"sweep-adoption-eligibility"))
                .child(page)
                .child(div().id("sweep-adoption-actions").flex().flex_wrap().gap_2().anchor_scroll(Some(self.check.anchor.clone()))
                    .when(self.can_review(cx), |actions| actions.child(control("sweep-adoption-review","후보 / 저장 위치 검토",57)
                        .track_focus(&self.check.focus).on_click(cx.listener(review))))
                    .child(control("sweep-adoption-close","채택 검토 닫기",58).on_click(cx.listener(request_close))))
                .when(self.confirm_discard, |panel| panel
                    .child(alert("sweep-adoption-discard-question","입력한 사본 이름, 경로와 사유를 버리시겠습니까?".to_owned()))
                    .child(div().flex().flex_wrap().gap_2()
                        .child(control("sweep-adoption-keep","계속 검토",59).on_click(action(cx,|view,_| {
                            if let Some(draft) = &mut view.sweep.adoption
                            {
                                draft.confirm_discard = false;
                            }
                        })))
                        .child(control("sweep-adoption-discard","입력 버리고 닫기",60).on_click(cx.listener(close))))))
    }

    fn copy_form(&self) -> Div
    {
        div().w_full().flex().flex_col().gap_3()
            .child(div().w_full().flex().gap_3().child(self.name.render()).child(self.path.render()))
            .child(self.reason.render())
            .child(status("sweep-adoption-copy-scope","원래 프로젝트의 개정과 결과를 유지하는 새 편집 사본입니다.".to_owned()))
    }

    fn candidate(&self, review: Option<&Value>, cx: &mut Context<Workspace>) -> Div
    {
        let panel = div().w_full().flex().flex_col().gap_2();
        let Some(review) = review else
        {
            return panel.child(status("sweep-adoption-need-review","새 작업 사본의 필수 입력을 검토하십시오.".to_owned()));
        };
        if review["can_apply"] != true
        {
            return panel.children(diagnostics(&review["issues"],"sweep-adoption-preview-issue"));
        }
        let rows = array(&review["changes"]).iter().enumerate().map(|(index,row)| {
            (format!("sweep-adoption-change-{index}"),vec![text(&row["label"]).to_owned(),text(&row["before_display"]).to_owned(),
                text(&row["after_display"]).to_owned(),text(&row["unit"]).to_owned()])
        }).collect();
        let summary = &review["copy_summary"];
        panel.child(table("sweep-adoption-changes","기준과 후보의 매개변수 수량",&["매개변수","기준 값","후보 값","단위"],rows))
            .when(summary["source_revision_matches_current"] == false, |panel| {
                panel.child(status("sweep-adoption-prior","새 사본은 이전 연구 기준 개정에서 시작합니다. 그 이후의 원본 편집은 기존 프로젝트에 보존됩니다.".to_owned()))
            })
            .child(div().flex().flex_wrap().gap_2()
                .child(control("sweep-adoption-before","기준 도형",61).aria_selected(self.show_before)
                    .when(self.show_before, |button| button.bg(rgb(0xe5eefc)))
                    .on_click(action(cx,|view,_| {
                        if let Some(draft) = &mut view.sweep.adoption
                        {
                            draft.show_before = true;
                        }
                    })))
                .child(control("sweep-adoption-after","후보 도형",62).aria_selected(!self.show_before)
                    .when(!self.show_before, |button| button.bg(rgb(0xe5eefc)))
                    .on_click(action(cx,|view,_| {
                        if let Some(draft) = &mut view.sweep.adoption
                        {
                            draft.show_before = false;
                        }
                    }))))
            .child(scene::drawing(&review["before_scene"],&review["scene"],self.show_before))
            .child(status("sweep-adoption-copy-count",format!("자료 원문 {}개 · {} B",
                summary["artifact_count"].as_u64().unwrap_or_default(),summary["artifact_bytes"].as_u64().unwrap_or_default())))
    }

    fn source(&self, review: Option<&Value>, cx: &mut Context<Workspace>) -> Div
    {
        let count = self.context["calculated_ordinal"].as_u64().map_or_else(|| "미기록".to_owned(), |index| format!("후보 {}",index+1));
        let mut panel = div().flex().flex_col().gap_2()
            .child(status("sweep-adoption-calculated",format!("최초 계산 {count}")))
            .child(control("sweep-adoption-show-source","고정 출처 식별자",61).aria_expanded(self.show_evidence)
                .on_click(action(cx,|view,_| {
                    if let Some(draft) = &mut view.sweep.adoption
                    {
                        draft.show_evidence = !draft.show_evidence;
                    }
                })))
            .when(self.show_evidence, |panel| panel
                .child(status("sweep-adoption-definition",format!("연구 정의 SHA-256 {}",text(&self.context["definition_hash"]))))
                .child(status("sweep-adoption-source-pin",format!("결과 식별 SHA-256 {}",text(&self.context["source_pin"]["identity_hash"]))))
                .child(status("sweep-adoption-dataset-pin",format!("복소 자료 SHA-256 {}",text(&self.context["source_pin"]["dataset_sha256"])))));
        if let Some(review) = review.filter(|candidate| candidate["can_apply"] == true)
        {
            let states = &review["states"];
            let fields = [("computation","계산"),("numerical","수치 수렴"),("physics","물리 검증"),
                ("manufacturing","제작"),("measurement","실측")];
            panel = panel.children(fields.into_iter().map(|(key,title)| {
                status(format!("sweep-adoption-state-{key}"),format!("{title} {}", evidence_state(&states[key])))
            }))
                .child(status("sweep-adoption-source-notice",text(&review["notice"]).to_owned()));
        }
        panel
    }
}

pub(super) fn begin(workspace: &mut Workspace, study: Uuid, ordinal: u64, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let target = workspace.update_results(|view,project| {
        if view.has_edit_draft()
        {
            view.sweep.error = Some("현재 열린 편집 초안을 먼저 적용하거나 닫으십시오.".to_owned());
            return None;
        }
        match project.sweep_selection_context(&json!({"study_id":study,"index":ordinal}))
        {
            Ok(context) =>
            {
                let draft = Draft::new(context,&scroll,window,cx);
                let target = (draft.name.handle(cx),draft.name.anchor.clone());
                view.sweep.adoption = Some(draft);
                view.sweep.error = None;
                Some(target)
            }
            Err(error) =>
            {
                view.sweep.error = Some(error.to_string());
                None
            }
        }
    }).flatten();
    if let Some((target,anchor)) = target
    {
        focus(Some(target.clone()),window,cx);
        reveal_focus(target,anchor,window,cx);
    }
    else
    {
        cx.notify();
    }
}

fn read_candidate(draft: &Draft, project: &Project, cx: &App) -> Result<Review>
{
    let input = draft.input(cx)?;
    Ok(Review {candidate:project.preview_sweep_selection(&input)?,input})
}

fn review(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let target = workspace.update_results(|view,project| {
        let draft = view.sweep.adoption.as_mut()?;
        draft.notice = None;
        draft.review = None;
        draft.review_stale = false;
        draft.confirm_discard = false;
        match read_candidate(draft,project,cx)
        {
            Ok(review) =>
            {
                draft.review = Some(review);
                draft.page = Page::Candidate;
                draft.show_before = false;
                Some((draft.candidate_tab.focus.clone(),draft.candidate_tab.anchor.clone()))
            }
            Err(error) =>
            {
                draft.notice = Some(error.to_string());
                None
            }
        }
    }).flatten();
    if let Some((target,anchor)) = target
    {
        focus(Some(target.clone()),window,cx);
        reveal_focus(target,anchor,window,cx);
    }
    else
    {
        cx.notify();
    }
}

fn input_changed(workspace: &mut Workspace, cx: &mut Context<Workspace>)
{
    workspace.update_results(|view,_| {
        if let Some(draft) = &mut view.sweep.adoption && draft.review.is_some() && draft.active_review(cx).is_none()
        {
            draft.review_stale = true;
        }
    });
    cx.notify();
}

fn request_close(workspace: &mut Workspace, event: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let changed = workspace.update_results(|view,_| {
        if let Some(draft) = &mut view.sweep.adoption && draft.changed(cx)
        {
            draft.confirm_discard = true;
            return true;
        }
        false
    }).unwrap_or(false);
    if changed
    {
        cx.notify();
    }
    else
    {
        close(workspace,event,window,cx);
    }
}

fn close(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let target = workspace.update_results(|view,_| {
        view.sweep.adoption = None;
        view.sweep.adoption_focus.clone()
    });
    focus(target,window,cx);
}

fn diagnostics(rows: &Value, id: &'static str) -> impl Iterator<Item=gpui::Stateful<Div>>
{
    array(rows).iter().enumerate().filter_map(move |(index,row)| {
        row["message_ko"].as_str().map(|message| alert(format!("{id}-{index}"),message.to_owned()))
    })
}

fn alert(id: impl Into<gpui::SharedString>, message: String) -> gpui::Stateful<Div>
{
    let id = id.into();
    div().id(id.clone()).accessibility_id(id).role(Role::Alert).aria_label(message.clone()).child(message)
}

fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or_default()
}

fn evidence_state(value: &Value) -> &'static str
{
    match value.as_str()
    {
        Some("completed") => "완료",
        Some("not_established") => "미확립",
        Some("unknown") => "미정",
        _ => "미기록",
    }
}
