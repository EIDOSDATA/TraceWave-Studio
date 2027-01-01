//! @brief 외부 정합망의 저장 결과를 선택하고 고정된 부하와 결합 조건을 같은 쪽에서 대조한다.

use super::*;
use crate::result_view::matching::MatchingView;
use crate::result_view::workbench::command;
use crate::workspace::FocusTarget;
use gpui::{Role, rgb};

mod navigation;
mod reading;
mod tables;

pub(super) use reading::open_stored;

/// @brief 차트와 표본 이동 뒤 도크에 가린 진입 위치를 화면 안으로 되돌린다.
pub(in crate::result_view::matching) struct Anchors
{
    choices: [FocusTarget; 32],
    summary: FocusTarget,
    chart: FocusTarget,
    page: FocusTarget,
    moves: [FocusTarget; 4],
    input: FocusTarget,
}

impl Anchors
{
    pub(in crate::result_view::matching) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            // 자료 목록은 최대 32개이며 모든 결과 단추 뒤에 요약(80)과 차트(81)가 온다.
            choices: std::array::from_fn(|i| FocusTarget::new(46 + i as isize, window, cx)),
            summary: FocusTarget::new(80, window, cx),
            chart: FocusTarget::new(81, window, cx),
            page: FocusTarget::new(82, window, cx),
            moves: std::array::from_fn(|i| FocusTarget::new(83 + i as isize, window, cx)),
            input: FocusTarget::new(87, window, cx),
        }
    }
}

impl View
{
    /// @brief 같은 회로와 목록으로 돌아와도 이전 단추의 요청은 새 선택으로 처리하지 않는다.
    fn take_choice(&mut self, page: Page, generation: Uuid) -> bool
    {
        if page != Page::Result || self.input_request() != generation || self.has_draft()
        {
            return false;
        }
        self.renew_input();
        true
    }

    /// @brief 화면을 다시 열 때 조회 개정이 달라졌으면 기존 결과의 초점과 조건을 이어 쓰지 않는다.
    pub(in crate::result_view::matching) fn follow_result_revision(&mut self, revision: &Value)
    {
        if self.stored.as_ref().is_some_and(|stored| stored.result.details["source"]["revision_id"] != *revision)
        {
            self.clear_result();
        }
    }
}

#[cfg(test)]
mod choice_tests
{
    use super::{Page, View};

    /// @brief 다른 단계에서 늦게 도착한 요청과 같은 결과 단추의 두 번째 실행을 모두 막는다.
    #[test]
    fn result_choices_expire_when_used_or_leaving_the_page()
    {
        let mut view = View::default();
        view.renew_input();
        let first = view.input_request();
        assert!(!view.take_choice(Page::Load, first));
        assert!(view.take_choice(Page::Result, first));
        assert!(!view.take_choice(Page::Result, first));
        let second = view.input_request();
        view.renew_input();
        assert!(!view.take_choice(Page::Result, second));
        let fresh = view.input_request();
        assert!(view.take_choice(Page::Result, fresh));
    }
}

impl MatchingView
{
    /// @brief 입력을 살펴보는 동안 결과나 진단이 달라졌는지 저장한 항목과 그 부하를 다시 열어 확인한다.
    pub(in crate::result_view::matching) fn reopen_outcome(&mut self, project: &Project) -> Option<FocusHandle>
    {
        let entry = self.coupling.stored.as_ref()?.result.entry.clone();
        open_stored(self, project, &entry);
        self.coupling.stored.is_none().then(|| self.result_focus.handle())
    }

    /// @brief 결과 원문을 읽지 못하면 이전 곡선과 수지를 해제하고 열려 있던 입력은 독립적으로 재검증한다.
    fn reject_outcome(&mut self, project: &Project, error: Error)
    {
        self.coupling.clear_result();
        let mut message = error.to_string();
        if self.coupling.load.is_some() && self.recheck_load(project).is_err()
        {
            message.push_str(" 선택한 부하의 원문도 확인할 수 없습니다.");
        }
        self.notice = Some((message, true));
    }

    /// @brief 저장한 결과나 방금 적용한 결과를 열면 첫 표본과 출처를 보여 준다.
    pub(in crate::result_view::matching) fn outcome_target(&self) -> FocusHandle
    {
        if self.coupling.stored.is_some()
        {
            self.outcome_focus.summary.handle()
        }
        else
        {
            self.result_focus.handle()
        }
    }

    /// @brief 기존 편집 초안은 원래 경로를 유지하고, 저장 결과는 회로에 연결된 항목만 노출한다.
    pub(in crate::result_view::matching) fn render_outcomes(&self, cx: &mut Context<Workspace>) -> Div
    {
        if let Some(draft) = &self.coupling.draft
        {
            return draft.render(self, cx);
        }
        let outcomes = array(&self.library["datasets"]).iter()
            .filter(|row| self.selected.is_string() && row["circuit_id"] == self.selected);
        let mut panel = div().w_full().min_w_0().flex().flex_col().gap_2().child(section_title("저장된 결합 결과"));
        let has_choices = outcomes.clone().next().is_some();
        let generation = self.coupling.input_request();
        let choices = outcomes.enumerate().map(|(index, entry)|
        {
            let selected = self.coupling.stored.as_ref().is_some_and(|stored| stored.result.entry["id"] == entry["id"]);
            let entry = entry.clone();
            let button = source_button(format!("matching-result-{index}"), show(&entry["name"]).to_owned(), 21 + index, selected);
            let button = command(button, cx, move |view, project|
            {
                if view.tab != Tab::Matching || !view.matching.coupling.take_choice(view.matching.page, generation)
                {
                    return None;
                }
                view.matching.open(project);
                open_stored(&mut view.matching, project, &entry);
                Some(view.matching.outcome_target())
            });
            if let Some(target) = self.outcome_focus.choices.get(index)
            {
                target.track(button)
            }
            else
            {
                div().child(button)
            }
        });
        panel = panel.child(div().id(format!("matching-result-choices-{generation}")).flex().flex_wrap().gap_2().children(choices));
        let Some(stored) = &self.coupling.stored else
        {
            if has_choices && self.notice.as_ref().is_some_and(|(_, failed)| *failed)
            {
                return panel.child(status("matching-result-empty",
                    "원본을 확인한 뒤 위 목록에서 결합 결과를 다시 선택하십시오.".to_owned())
                    .p_2().bg(rgb(0xfff1d5)).text_color(rgb(0x793a00)));
            }
            let message = if self.selected.is_null()
            {
                "저장된 회로에서 결합 결과를 조회할 회로를 선택하십시오."
            }
            else
            {
                "저장된 결합 결과를 고르거나 입력 데이터에서 새 결합을 검토하십시오."
            };
            return panel.child(status("matching-result-empty", message.to_owned()));
        };
        let source = format!("파생 자료 {} · 원본 부하 {}",
            show(&stored.result.entry["name"]), show(&stored.load.entry["name"]));
        let summary = div().id("matching-result-overview").accessibility_id("matching-result-overview")
            .role(Role::Group).aria_label(source.clone()).p_2().border_1().border_color(rgb(0xd5deea))
            .focus(|style| style.border_color(rgb(0x1464ce))).bg(rgb(0xf4f7fb))
            .child(status("matching-result-source", source))
            .child(status("matching-result-limits",
                "고정 부하의 이상 RLC 응답입니다. 방사 효율, 실제 부품 손실과 공차는 평가하지 않습니다.".to_owned())
                .text_xs().p_1().bg(rgb(0xfff7e6)).text_color(rgb(0x874800)));
        panel.gap_1().child(self.outcome_focus.summary.track_section(summary))
            .child(stored.chart(&self.outcome_focus.chart, self.viewport.bounds().size.height))
            .child(stored.navigation(&self.outcome_focus, cx))
            .child(stored.tables())
    }

    /// @brief 조회 시점과 결합 입력 개정을 구분하고 목표 평가가 없으면 공백을 추정으로 채우지 않는다.
    pub(in crate::result_view::matching) fn result_properties(&self) -> Div
    {
        let panel = div().p_3().min_w_0().flex().flex_col().gap_2();
        let Some(stored) = &self.coupling.stored else
        {
            return panel.child(status("matching-result-no-properties", "저장 결과를 선택하면 결합 조건을 표시합니다.".to_owned()));
        };
        let source = &stored.result.details;
        let entry = &stored.result.entry;
        let assessments = array(&source["historical_assessments"]);
        panel.child(conditions(&stored.basis, &source["descriptor"]))
            .child(status("matching-result-kind", format!("원래 {} 부하 · 결합 S11", show(&stored.basis["source_kind"]))))
            .child(status("matching-result-circuit", format!("회로 {}", show(&entry["circuit_id"]))))
            .child(status("matching-result-created", format!("결합 입력 개정 {}", show(&entry["created_revision"]))))
            .child(status("matching-result-revision", format!("조회 개정 {}", show(&source["source"]["revision_id"]))))
            .child(status("matching-result-id", format!("파생 자료 {}", show(&entry["id"]))))
            .child(status("matching-result-digest", format!("파생 복소 자료 SHA-256 {}", show(&source["pin"]["dataset_sha256"]))))
            .child(status("matching-result-load-id", format!("원래 부하 {}", show(&stored.load.entry["id"]))))
            .child(status("matching-result-load-digest", format!("원래 부하 SHA-256 {}", show(&stored.load.details["pin"]["dataset_sha256"]))))
            .when(assessments.is_empty(), |panel|
            {
                panel.child(status("matching-result-assessment-empty", "저장 목표 평가 미정".to_owned()))
            })
            .children(assessments.iter().enumerate().map(|(index, entry)|
            {
                status(format!("matching-result-assessment-{index}"), format!("평가 {} · 목표 개정 {}",
                    show(&entry["name"]), show(&entry["target_revision_id"])))
            }))
    }
}
