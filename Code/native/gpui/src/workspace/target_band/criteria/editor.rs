//! @brief 지표별 조건과 기존 한계, 지정 방식, 새 수치를 같은 행에 맞춰 비교한다.

use super::navigation::Selection;
use super::{CriteriaDraft, CriterionDraft, METRICS, Mode, Workspace, label};
use crate::workspace::named_control;
use gpui::{Context, Div, KeyDownEvent, Role, div, prelude::*, rems, rgb};

impl CriterionDraft
{
    /// @brief 현재 방식은 원 안의 점으로, 키보드 초점은 밑줄과 짙은 테두리로 구별한다.
    fn choices(&self, index: usize, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let (metric, title) = METRICS[index];
        div().id(format!("target-criteria-choices-{metric}"))
            .accessibility_id(format!("target-criteria-choices-{metric}"))
            .role(Role::RadioGroup).aria_label(format!("{title} 지정 방식"))
            .flex().flex_wrap().gap_1().flex_basis(rems(20.)).flex_grow(1.).min_w_0()
            .children(Mode::ORDER.into_iter().map(|mode|
            {
                let position = mode.index();
                let selected = self.mode == mode;
                let (mark, toggled) = if selected
                {
                    ("●", gpui::accesskit::Toggled::True)
                }
                else
                {
                    ("○", gpui::accesskit::Toggled::False)
                };
                let caption = format!("{mark} {}", mode.label());
                named_control(format!("target-criteria-mode-{metric}-{}", mode.key()), caption,
                    120 + index as isize * 5 + position as isize)
                    .px_1().track_focus(&self.choices[position]).role(Role::RadioButton)
                    .aria_label(format!("{title} {}", mode.label())).aria_selected(selected).aria_toggled(toggled)
                    .when(selected, |button| button.border_color(rgb(0x1464ce)).bg(rgb(0xdceaf8)))
                    .focus(|style| style.border_color(rgb(0x0b2545)).underline())
                    .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
                    {
                        if let Some(next) = mode.adjacent(&event.keystroke)
                        {
                            cx.stop_propagation();
                            view.set_criterion_mode(index, next, Selection::Arrow, window, cx);
                        }
                    }))
                    .on_click(cx.listener(move |view, _, window, cx|
                    {
                        view.set_criterion_mode(index, mode, Selection::Activate, window, cx);
                    }))
            }))
    }

    /// @brief 저장한 0과 빈 한계를 구분하고 코어가 쓰는 비율을 그대로 표시한다.
    fn initial_limit(&self) -> String
    {
        match self.initial_mode
        {
            Mode::Value if self.unit == "1" => self.initial_value.clone(),
            Mode::Value => format!("{} {}", self.initial_value, self.unit),
            mode => mode.label().to_owned(),
        }
    }

    /// @brief 수치 입력을 숨겨도 미정과 지정하지 않은 상태는 서로 다른 설명으로 표시한다.
    fn row(&self, index: usize, alert: Option<gpui::Stateful<Div>>, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let (metric, title) = METRICS[index];
        let unit = if self.unit == "1"
        {
            "비율"
        }
        else
        {
            self.unit.as_str()
        };
        let condition = div().flex().flex_col().gap_1().min_w_0().flex_basis(rems(11.)).flex_grow(1.)
            .child(label(format!("target-criteria-draft-{metric}-condition"),
                format!("{title} · {} · {unit}", self.operator)).text_color(rgb(0x20344c)))
            .child(label(format!("target-criteria-initial-{metric}"), format!("기존 한계 · {}", self.initial_limit())))
            .when_some(tracewave_core::Project::desktop_criterion_limits(metric), |details, (lower, upper)|
            {
                let range = match lower
                {
                    Some(lower) => format!("{lower}~{upper}"),
                    None => format!("{upper} {unit} 이하"),
                };
                details.child(label(format!("target-criteria-range-{metric}"), format!("입력 범위 · {range}")))
            });
        let field = div().min_w_0().flex_basis(rems(14.)).flex_grow(2.);
        let current = match self.mode
        {
            Mode::Value => field.flex().flex_col().gap_1().child(self.input.clone()).children(alert),
            Mode::Absent => field.child(label(format!("target-criteria-usage-{metric}"),
                "이 지표를 평가 기준에서 제외합니다.".to_owned())),
            Mode::Missing => field.child(label(format!("target-criteria-usage-{metric}"),
                "지표를 포함하고 한계는 비워 둡니다.".to_owned())),
        };
        div().id(format!("target-criteria-draft-{metric}")).anchor_scroll(Some(self.anchor.clone()))
            .accessibility_id(format!("target-criteria-draft-{metric}")).role(Role::Group)
            .aria_label(title).w_full().flex().flex_wrap().items_center().gap_2()
            .min_h(rems(5.8)).p_2().border_b_1().border_color(rgb(0xc6d3df)).bg(rgb(0xffffff))
            .child(condition).child(self.choices(index, cx)).child(current)
    }
}

impl CriteriaDraft
{
    /// @brief 지정 방식을 바꿀 때도 대상과 조작 안내를 편집 영역 위에 유지한다.
    pub(in crate::workspace::target_band) fn render(&self, has_banner: bool, cx: &mut Context<Workspace>) -> Div
    {
        let issues = self.issues(cx);
        div().w_full().flex().flex_col()
            .child(div().flex().flex_wrap().justify_between().gap_2().p_2().bg(rgb(0xe4ebf3))
                .child(label("target-criteria-edit-target", format!("선택 목표 · {}", self.target_name)))
                .child(label("target-criteria-edit-keys", "방향키로 지정 방식 선택 · Tab으로 다음 항목 이동".to_owned())))
            .children(self.metrics.iter().enumerate().map(|(index, draft)|
            {
                draft.row(index, issues.alert(index, has_banner, &draft.unit), cx)
            }))
    }
}
