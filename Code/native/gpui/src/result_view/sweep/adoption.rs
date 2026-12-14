//! @brief 편집 사본의 필수 입력과 봉인 후보의 읽기 전용 전후 검토를 연결한다.

use gpui::{App, Context, Div, FocusHandle, Role, ScrollHandle, Subscription, Window, div, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::{Project, Result};
use uuid::Uuid;

use super::super::{array, status, table};
use crate::board_scene::comparison_drawing;
use crate::result_view::measurement::editor::{Input, Review, focus, reveal_focus};
use crate::workspace::{Workspace, section_title};

mod controls;
mod delivery;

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
    controls: Box<controls::Controls>,
    origin: Option<FocusHandle>,
    page: Page,
    review: Option<Review>,
    review_stale: bool,
    notice: Option<String>,
    show_before: bool,
    show_evidence: bool,
    confirm_discard: bool,
    _inputs: [Subscription;3],
    workspace_available: bool,
    publication: Option<Value>,
}

impl Draft
{
    fn new(context: Value, workspace_available: bool, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let defaults = &context["defaults"];
        let name = Input::new("sweep-adoption-name","새 프로젝트 이름",text(&defaults["name"]).to_owned(),54,scroll,window,cx);
        let path = Input::new("sweep-adoption-path","새 프로젝트 경로",text(&defaults["path"]).to_owned(),55,scroll,window,cx);
        let reason = Input::new("sweep-adoption-reason","채택 사유",text(&defaults["reason"]).to_owned(),56,scroll,window,cx);
        let inputs = [&name,&path,&reason].map(|field| field.observe_change(cx, input_changed));
        let controls = Box::new(controls::Controls::new(window, cx));
        Self {context,name,path,reason,controls,origin:None,page:Page::Copy,review:None,review_stale:false,notice:None,
            show_before:false,show_evidence:false,confirm_discard:false,_inputs:inputs,workspace_available,publication:None}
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
        active_candidate(review, self.input(cx).ok().as_ref(), self.review_stale)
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
        if let Some(publication) = &self.publication
        {
            return self.render_publication(publication,cx);
        }
        if self.confirm_discard
        {
            return self.confirmation(cx);
        }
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
                .child(self.tabs(cx))
                .when_some(self.notice.as_deref(), |panel, message| panel.child(alert("sweep-adoption-notice",message.to_owned())))
                .when(self.review.is_some() && current.is_none(), |panel|
                {
                    panel.child(alert("sweep-adoption-stale","입력이 바뀌었습니다. 현재 입력으로 다시 검토하십시오.".to_owned()))
                })
                .children(diagnostics(&self.context["eligibility"]["issues"],"sweep-adoption-eligibility"))
                .child(page)
                .child(self.actions(current, cx)))
    }

    fn copy_form(&self) -> Div
    {
        div().w_full().flex().flex_col().gap_3()
            .child(div().w_full().flex().gap_3().child(self.name.render()).child(self.path.render()))
            .child(self.reason.render())
            .child(status("sweep-adoption-copy-scope","원래 프로젝트의 개정과 결과를 유지하는 새 편집 사본입니다.".to_owned()))
            .when(!self.workspace_available, |panel| panel.child(status("sweep-adoption-need-workspace",
                "새 사본을 생성하려면 작업 영역의 projects 폴더에서 원래 프로젝트를 여십시오.".to_owned())))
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
        let rows = array(&review["changes"]).iter().enumerate().map(|(index,row)|
        {
            (format!("sweep-adoption-change-{index}"),vec![text(&row["label"]).to_owned(),text(&row["before_display"]).to_owned(),
                text(&row["after_display"]).to_owned(),text(&row["unit"]).to_owned()])
        }).collect();
        let summary = &review["copy_summary"];
        panel.child(table("sweep-adoption-changes","기준과 후보의 매개변수 수량",&["매개변수","기준 값","후보 값","단위"],rows))
            .when(summary["source_revision_matches_current"] == false, |panel|
            {
                panel.child(status("sweep-adoption-prior","새 사본은 이전 연구 기준 개정에서 시작합니다. 그 이후의 원본 편집은 기존 프로젝트에 보존됩니다.".to_owned()))
            })
            .child(self.drawings(cx))
            .child(comparison_drawing(&review["before_scene"],&review["scene"],self.show_before))
            .child(status("sweep-adoption-copy-count",format!("자료 원문 {}개 · {} B",
                summary["artifact_count"].as_u64().unwrap_or_default(),summary["artifact_bytes"].as_u64().unwrap_or_default())))
    }

    fn source(&self, review: Option<&Value>, cx: &mut Context<Workspace>) -> Div
    {
        let count = self.context["calculated_ordinal"].as_u64().map_or_else(|| "미기록".to_owned(), |index| format!("후보 {}",index+1));
        let mut panel = div().flex().flex_col().gap_2()
            .child(status("sweep-adoption-calculated",format!("최초 계산 {count}")))
            .child(self.evidence(cx))
            .when(self.show_evidence, |panel| panel
                .child(status("sweep-adoption-definition",format!("연구 정의 SHA-256 {}",text(&self.context["definition_hash"]))))
                .child(status("sweep-adoption-source-pin",format!("결과 식별 SHA-256 {}",text(&self.context["source_pin"]["identity_hash"]))))
                .child(status("sweep-adoption-dataset-pin",format!("복소 자료 SHA-256 {}",text(&self.context["source_pin"]["dataset_sha256"])))));
        if let Some(review) = review.filter(|candidate| candidate["can_apply"] == true)
        {
            let states = &review["states"];
            let fields = [("computation","계산"),("numerical","수치 수렴"),("physics","물리 검증"),
                ("manufacturing","제작"),("measurement","실측")];
            panel = panel.children(fields.into_iter().map(|(key,title)|
            {
                status(format!("sweep-adoption-state-{key}"),format!("{title} {}", evidence_state(&states[key])))
            }))
                .child(status("sweep-adoption-source-notice",text(&review["notice"]).to_owned()));
        }
        panel
    }
}

impl super::SweepView
{
    /// @brief 비교에서 연 검토의 복귀 위치는 스윕 목록의 현재 행과 독립적으로 보존한다.
    pub(in crate::result_view) fn review_comparison(
        &mut self, context: Value, origin: FocusHandle, project: &Project,
        scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>,
    ) -> FocusHandle
    {
        let mut draft = Draft::new(context, project.sweep_selection_workspace_available(), scroll, window, cx);
        let target = draft.name.handle(cx);
        reveal_focus(target.clone(), draft.name.anchor.clone(), window, cx);
        draft.origin = Some(origin);
        self.adoption = Some(draft);
        target
    }
}

pub(super) fn begin(workspace: &mut Workspace, source: Option<(Uuid,u64)>, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let target = workspace.update_results(|view,project|
    {
        if view.has_edit_draft()
        {
            view.sweep.error = Some("현재 열린 편집 초안을 먼저 적용하거나 닫으십시오.".to_owned());
            return None;
        }
        match project.recover_sweep_selection()
        {
            Ok(Some(publication)) =>
            {
                let context = json!({"label":"이전에 보낸 후보 채택", "defaults":publication["input"]});
                let mut draft = Draft::new(context,true,&scroll,window,cx);
                draft.publication = Some(publication);
                let target = draft.controls.close.handle();
                view.sweep.adoption = Some(draft);
                view.sweep.recovery_available = true;
                view.sweep.error = None;
                return Some((target, None));
            }
            Err(error) =>
            {
                view.sweep.error = Some(error.to_string());
                return None;
            }
            Ok(None) => (),
        }
        let Some((study,ordinal)) = source else
        {
            view.sweep.recovery_available = false;
            view.sweep.error = Some("보존한 후보 채택 접수가 없습니다.".to_owned());
            return None;
        };
        match project.sweep_selection_context(&json!({"study_id":study,"index":ordinal}))
        {
            Ok(context) =>
            {
                let draft = Draft::new(context,project.sweep_selection_workspace_available(),&scroll,window,cx);
                let target = (draft.name.handle(cx), Some(draft.name.anchor.clone()));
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
        if let Some(anchor) = anchor
        {
            reveal_focus(target,anchor,window,cx);
        }
    }
    else
    {
        cx.notify();
    }
}

/// @brief 조합 중인 값, 검토 뒤 바뀐 값과 이미 무효화된 검토는 게시에 쓰지 않는다.
fn active_candidate<'a>(review: &'a Review, input: Option<&Value>, stale: bool) -> Option<&'a Value>
{
    (!stale && input == Some(&review.input)).then_some(&review.candidate)
}

fn read_candidate(draft: &Draft, project: &Project, cx: &App) -> Result<Review>
{
    let input = draft.input(cx)?;
    Ok(Review {candidate:project.preview_sweep_selection(&input)?,input})
}

fn review(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let target = workspace.update_results(|view,project|
    {
        let draft = view.sweep.adoption.as_mut()?;
        if draft.publication.is_some() || draft.confirm_discard || !draft.can_review(cx)
        {
            return None;
        }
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
                Some(draft.controls.tabs[1].handle())
            }
            Err(error) =>
            {
                draft.notice = Some(error.to_string());
                Some(draft.controls.tabs[0].handle())
            }
        }
    }).flatten();
    focus(target, window, cx);
}

fn input_changed(workspace: &mut Workspace, cx: &mut Context<Workspace>)
{
    workspace.update_results(|view,_|
    {
        if let Some(draft) = &mut view.sweep.adoption && draft.review.is_some() && draft.active_review(cx).is_none()
        {
            draft.review_stale = true;
        }
    });
    cx.notify();
}

/// @brief 입력 조합 중에는 닫기를 보류하고 변경된 초안은 명시한 선택이 있을 때만 버린다.
fn request_close(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let target = workspace.update_results(|view, _|
    {
        let draft = view.sweep.adoption.as_mut()?;
        if let Some(handle) = draft.composing(cx)
        {
            return Some(handle);
        }
        if draft.changed(cx)
        {
            draft.confirm_discard = true;
            return Some(draft.controls.keep.handle());
        }
        None
    }).flatten();
    if target.is_some()
    {
        focus(target, window, cx);
    }
    else
    {
        close(workspace, window, cx);
    }
}

impl super::SweepView
{
    /// @brief 비교 슬롯과 후보 목록 중 채택 검토를 시작한 실제 위치를 우선한다.
    pub(super) fn take_adoption_origin(&mut self) -> FocusHandle
    {
        self.adoption.take().and_then(|draft| draft.origin)
            .unwrap_or_else(|| self.adoption_focus.clone())
    }
}

fn close(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let target = workspace.update_results(|view, _| view.sweep.take_adoption_origin());
    focus(target, window, cx);
}

fn diagnostics(rows: &Value, id: &'static str) -> impl Iterator<Item=gpui::Stateful<Div>>
{
    array(rows).iter().enumerate().filter_map(move |(index,row)|
    {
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

#[cfg(test)]
mod tests
{
    use super::{Review, active_candidate};
    use serde_json::json;

    /// @brief 화면에 보인 검토와 사유·출처·기준 개정이 모두 일치할 때만 게시 정보를 돌려준다.
    #[test]
    fn only_an_unchanged_review_can_be_published()
    {
        let review = Review
        {
            input: json!({"name":"후보 사본", "path":"사본", "reason":"검토 완료", "expected_revision":"R1",
                "study_id":"study", "index":2, "source_pin":{"identity_hash":"identity", "dataset_sha256":"original"}}),
            candidate: json!({"can_apply":true,"review_hash":"checked"}),
        };
        assert_eq!(active_candidate(&review, Some(&review.input), false), Some(&review.candidate));
        assert!(active_candidate(&review, None, false).is_none());
        assert!(active_candidate(&review, Some(&review.input), true).is_none());
        for path in ["/reason", "/name", "/path", "/expected_revision", "/index", "/source_pin/dataset_sha256"]
        {
            let mut changed = review.input.clone();
            *changed.pointer_mut(path).unwrap() = json!("변경");
            assert!(active_candidate(&review, Some(&changed), false).is_none());
        }
    }
}
