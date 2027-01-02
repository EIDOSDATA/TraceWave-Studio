//! @brief 연구 입력과 검토한 계획은 본문에, 원본 조건과 계획 상태는 속성에 표시한다.

use super::{Feedback, GridStudy, PlanStatus, StudyPage, Workspace, control, feedback::Target, label, message, navigation::command,
    plan_table, section_title, shown, text, uuid};
use crate::workspace::control_frame_base;
use gpui::{Context, Div, FontWeight, KeyDownEvent, Role, Stateful, div, prelude::*, rgb};
use serde_json::Value;
use uuid::Uuid;

impl GridStudy
{
    /// @brief 입력과 개정이 검토한 계획에 일치할 때만 해당 계획과 저장 명령을 함께 표시한다.
    pub(in crate::workspace) fn render(
        &mut self, current: Option<Uuid>, stacked: bool, cx: &mut Context<Workspace>,
    ) -> (Div, Div)
    {
        let saved = matches!(self.status, PlanStatus::Saved(_));
        let active = current == Some(self.revision) && !saved;
        let composing = self.composing(cx);
        self.warn_composition &= composing;
        let needs_input = matches!(self.error, Some(Feedback::Input | Feedback::Rejected { .. }))
            || (active && matches!(self.status, PlanStatus::Ready { .. }));
        let draft = needs_input.then(|| self.values(cx));
        let ready = match (&self.status, &draft)
        {
            (PlanStatus::Ready { input, plan, .. }, Some(Ok(values))) if active && values == input => Some(plan.report()),
            _ => None,
        };
        let problem = self.error.as_ref().and_then(|feedback|
        {
            feedback.current(draft.as_ref(), composing, self.recording.frequencies(cx))
        });
        let inline = problem.as_ref().filter(|issue| !saved && match (self.page, issue.target)
        {
            (StudyPage::Setup, Target::Timeout) => true,
            (StudyPage::Setup, Target::Level(index)) => index < self.levels.len(),
            (StudyPage::Recording, Target::Recording(_)) => true,
            (StudyPage::Criteria, Target::Criterion { profile, .. }) => self.criteria.is_open(profile),
            _ => false,
        });
        let compact = stacked && self.page == StudyPage::Recording && !saved;
        let together = compact && ready.is_some() && problem.is_none() && !self.warn_composition;
        self.review_focus.set_layout(compact && (ready.is_none() || together), together);
        let mut body = div().w_full().min_w_0().flex().flex_col().gap_3()
            .when(compact, |pane| pane.gap_2())
            .child(self.heading(saved));
        if let PlanStatus::Saved(receipt) = &self.status
        {
            body = body.child(self.saved_study(receipt, cx));
        }
        else
        {
            let page = match self.page
            {
                StudyPage::Setup => self.setup(inline, cx),
                StudyPage::Recording => self.recording.render(inline, stacked, cx),
                StudyPage::Criteria =>
                {
                    let count = self.level_values(cx).ok().map(|levels| levels.len());
                    self.criteria.render(count, inline, cx)
                }
            };
            let review = self.review(active, ready, together);
            let review = if together
            {
                let panel = div().w_full().flex().flex_col().gap_1().child(review)
                    .child(self.actions(active, true, true, cx));
                self.review_focus.track(panel, self.plan_focus.clone(), self.actions.clone())
            }
            else
            {
                review
            };
            body = body.child(self.navigation.tabs(self.page, cx)).child(page).child(review);
        }
        let body = body.when_some(problem.as_ref().filter(|_| inline.is_none()), |body, issue|
            {
                body.child(issue.alert())
            })
            .when(self.warn_composition, |body|
            {
                body.child(message("grid-study-composition", Role::Alert,
                    "입력 중인 글자를 확정하거나 조합을 취소한 뒤 이동하십시오.".to_owned())
                    .p_2().bg(rgb(0xfff6e6)).text_color(rgb(0x85450b)))
            })
            .when(!together, |body|
            {
                let bar = self.actions(active, ready.is_some(), false, cx);
                if compact && ready.is_none()
                {
                    body.child(self.review_focus.track(div().w_full().child(bar),
                        self.plan_focus.clone(), self.actions.clone()))
                }
                else
                {
                    body.child(bar)
                }
            })
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx|
            {
                if event.keystroke.key == "escape" && view.grid_study.as_ref().is_some_and(|study| !study.composing(cx))
                {
                    view.close_grid_study(window, cx);
                    cx.stop_propagation();
                }
            }));
        let summary = if stacked && ready.is_some() && self.page == StudyPage::Criteria
        {
            Some(self.criteria.minimum_notice("grid-study-criteria-summary", Some(self.levels.len()), cx))
        }
        else
        {
            None
        };
        (body, self.properties(active, ready, problem.is_some(), summary))
    }

    /// @brief 방사와 판정 탭으로 돌아오면 현재 탭을 포함한 이름을 읽고 첫 명령으로 이동할 수 있다.
    fn heading(&self, saved: bool) -> Div
    {
        let title = "격자 수렴 연구";
        let section = if saved
        {
            "저장한 연구"
        }
        else
        {
            match self.page
            {
                StudyPage::Setup => "격자와 해석 조건",
                StudyPage::Recording => "방사와 독립 손실",
                StudyPage::Criteria => "초기 판정 기준",
            }
        };
        let heading = div().id("grid-study-header").accessibility_id("grid-study-header")
            .role(Role::Group).aria_label(format!("{title} · {section}"))
            .border_2().border_color(gpui::rgba(0)).focus(|style| style.border_color(rgb(0x1464ce)))
            .child(section_title(title));
        self.navigation.heading.track(heading)
    }

    /// @brief 저장 후에는 실행을 자동으로 시작하지 않고 방금 저장한 연구를 열 수 있게 한다.
    fn saved_study(&self, receipt: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let study = text(&receipt["study_id"]);
        let snapshot = text(&receipt["snapshot"]["snapshot_id"]);
        let target = &self.navigation.saved_action;
        let confirmation = div().flex().flex_col().gap_3()
            .child(message("grid-study-saved", Role::Status, format!(
                "연구 저장 완료 · 연구 {study} · 스냅샷 {snapshot}"))
                .p_2().bg(rgb(0xe9f7f1)).text_color(rgb(0x105a43)))
            .when_some(uuid(&receipt["study_id"]), |body, id|
            {
                let button = primary("grid-study-open-progress", "저장한 연구 진행 열기", 62);
                let open = command(button, cx, move |view, window, cx|
                {
                    view.open_study_progress(Some(id), window, cx);
                });
                body.child(div().flex().child(open.track_focus(&target.handle())))
            });
        target.track_trailing_preview(confirmation)
    }

    /// @brief 변경 전 계획과 현재 입력이 섞이지 않도록 상태에 맞는 안내만 노출한다.
    fn review(&self, active: bool, ready: Option<&Value>, together: bool) -> Div
    {
        let body = div().min_w_0();
        if !active
        {
            return body.child(message("grid-study-stale", Role::Alert,
                "현재 저장 개정이 바뀌었습니다. 연구 초안을 다시 여십시오.".to_owned())
                .p_2().bg(rgb(0xfff6e6)).text_color(rgb(0x85450b)));
        }
        if let Some(report) = ready
        {
            return body.child(div().id("grid-study-plan-review").accessibility_id("grid-study-plan-review")
                .role(Role::Group).aria_label("격자 연구 계획 검토").track_focus(&self.plan_focus)
                .anchor_scroll(Some(self.plan_anchor.clone())).border_2().border_color(gpui::rgba(0))
                .focus(|style| style.border_color(rgb(0x1464ce))).child(plan_table(report, together)));
        }
        match self.status
        {
            PlanStatus::Checking(_) => body.child(message("grid-study-working", Role::Status,
                "격자 수준의 실행 입력을 검사 중입니다.".to_owned())),
            PlanStatus::Ready { .. } => body.child(message("grid-study-recheck", Role::Status,
                "변경한 입력으로 계획을 다시 확인하십시오.".to_owned())
                .p_2().bg(rgb(0xfff6e6)).text_color(rgb(0x85450b))),
            _ => body,
        }
    }

    /// @brief 저장은 계획 확인과 구분하고 창이 좁으면 명령을 다음 줄에 이어서 표시한다.
    fn actions(&self, active: bool, ready: bool, together: bool, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let close = control("grid-study-close", "닫기", 63).track_focus(&self.actions[0]);
        let mut actions = div().id("grid-study-actions").anchor_scroll(Some(self.actions_anchor.clone()))
            .flex().flex_wrap().justify_end().gap_2().border_t_1().border_color(rgb(0xd5deea)).pt_3()
            .when(together, |bar| bar.pt_1())
            .child(command(close, cx, Workspace::close_grid_study));
        if active
        {
            let check = control("grid-study-check", "계획 확인", 64).track_focus(&self.actions[1]);
            actions = actions.child(command(check, cx, Workspace::check_grid_study));
        }
        if ready && let PlanStatus::Ready { command: checked, .. } = self.status
        {
            let save = primary("grid-study-save", "새 연구 저장", 65).track_focus(&self.actions[2]);
            let save = command(save, cx, move |view, window, cx| view.publish_grid_study(checked, window, cx));
            actions = actions.child(div().id(format!("grid-study-checked-{checked}")).flex().child(save));
        }
        actions
    }

    /// @brief 원본 조건의 수치와 계획 확인이 끝난 후보의 수치를 구분한다.
    fn properties(&self, active: bool, ready: Option<&Value>, has_error: bool, summary: Option<Stateful<Div>>) -> Div
    {
        let state = match self.status
        {
            PlanStatus::Saved(_) => "연구 저장 완료",
            _ if !active => "개정 변경 · 저장 불가",
            PlanStatus::Checking(_) => "계획 확인 중",
            PlanStatus::Ready { .. } if ready.is_some() => "계획 확인 완료 · 저장 가능",
            PlanStatus::Ready { .. } => "입력 변경 · 재확인 필요",
            PlanStatus::Empty if has_error => "연구 초안 · 입력 확인 필요",
            PlanStatus::Empty => "연구 초안 · 계획 확인 전",
        };
        let source = &self.template["settings"];
        let sheet = div().min_w_0().flex().flex_col().gap_2().p_3()
            .child(section_title("격자 연구").text_sm().font_weight(FontWeight::SEMIBOLD))
            .child(label("grid-study-state", state.to_owned()).text_color(rgb(0x1157b3)))
            .child(label("grid-study-level-count", format!("격자 수준 {}개", self.levels.len())))
            .children(summary)
            .child(section_title("원본 해석 조건").text_sm().font_weight(FontWeight::SEMIBOLD).pt_2())
            .child(label("grid-study-origin", format!("저장 조건 {} · 입력 개정 {}", self.name, self.revision)))
            .child(label("grid-study-source-grid", format!("기준 격자 {}", shown(&source["grid_mm"], "mm"))))
            .child(label("grid-study-source-samples", format!("주파수 표본 {}", shown(&source["frequency_hz"]["count"], "점"))))
            .when_some(ready, |sheet, report|
            {
                sheet.child(section_title("검토한 계획").text_sm().font_weight(FontWeight::SEMIBOLD).pt_2())
                    .child(label("grid-study-unique-count", format!("서로 다른 격자 {}", shown(&report["distinct_mesh_count"], "개"))))
                    .child(label("grid-study-time-budget", format!("첫 실행 시간 상한 합계 {}",
                        shown(&report["first_pass_timeout_seconds"], "초"))))
            });
        let help = match self.page
        {
            StudyPage::Setup => "원본 조건은 유지됩니다. 연구 저장 후 진행 탭에서 실행을 선택할 수 있습니다.",
            StudyPage::Recording => "방사와 독립 손실의 기록 요청은 이 연구에만 적용됩니다.",
            StudyPage::Criteria => "저장한 연구의 판정 기준은 고정되며 과거 결과의 판정은 바뀌지 않습니다.",
        };
        sheet.when(!matches!(self.status, PlanStatus::Saved(_)), |sheet|
        {
            sheet.child(label("grid-study-policy", help.to_owned()).p_2().bg(rgb(0xf0f5fc)))
        })
    }
}

/// @brief 진행 화면을 여는 동작과 새 연구 저장을 각각 해당 단계의 기본 명령으로 표시한다.
fn primary(id: &'static str, title: &'static str, order: isize) -> Stateful<Div>
{
    control_frame_base(id, title, order).child(title).border_1()
        .bg(rgb(0x1464ce)).border_color(rgb(0x1464ce)).text_color(rgb(0xffffff))
        .hover(|button| button.bg(rgb(0x1157b3)))
        .focus(|button| button.bg(rgb(0xdceaf8)).text_color(rgb(0x0b2545))
            .border_color(rgb(0x102f52)).underline())
}
