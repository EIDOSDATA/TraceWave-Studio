//! @brief 독립 손실 설정에서 방사 기록과 잔차 입력의 관계를 보여 준다.

use super::{LossDraft, RECORDING, Workspace, control, label, section_title};
use super::feedback::Location;
use super::super::output_controls::{choice, input};
use gpui::{Context, Div, KeyDownEvent, Role, div, prelude::*, rgb};

impl LossDraft
{
    /// @brief 설정의 저장과 실제 해석 지원을 구별하고 변경한 입력에만 오류를 표시한다.
    pub(in crate::workspace::solver_conditions) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        let error = error.filter(|_|
        {
            self.rejected.as_ref().is_none_or(|(rows, _)|
            {
                self.review_input(cx).is_some_and(|input| input.comparisons == *rows)
            })
        });
        let recording_error = self.notice(Location::Recording, error);
        let show_basis = self.radiation_hz.is_some() || recording_error.is_none();
        let residual_error = self.notice(Location::Residual, error);
        // 같은 조건으로 돌아와도 취소한 초안의 명령이나 접근성 요소를 다시 쓰지 않는다.
        let command = self.command;
        let current = move |view: &Workspace| view.conditions.as_ref()
            .and_then(|state| state.loss_draft.as_ref()).is_some_and(|draft| draft.command == command);
        div().flex().flex_col().gap_2()
            .child(div().id(format!("solver-loss-form-{command}")).flex().flex_col().gap_2()
                .child(section_title("새 독립 손실 조건 편집"))
                .child(label("solver-loss-source", format!("기준 조건 {}", self.source_name)))
                .child(input("solver-loss-input", 0, &self.name, &self.name_focus, self.notice(Location::Name, error)))
                .child(div().id("solver-loss-options").flex().flex_wrap().gap_2()
                    .role(Role::Group).aria_label("독립 손실 기록 선택")
                    .children(RECORDING.into_iter().enumerate().map(|(index, (id, title, enabled))|
                    {
                        self.options[index].track(choice(id, title, 35 + index as isize, self.enabled == enabled)
                            .on_click(cx.listener(move |view, _, _, cx|
                            {
                                if current(view)
                                {
                                    view.set_loss_enabled(enabled, cx);
                                }
                            })))
                    })))
                .children(recording_error)
                .when(self.enabled, |pane|
                {
                    let basis = self.radiation_hz.as_ref().map_or_else(
                        || "기준 조건에 NF2FF 방사 기록이 없습니다. 먼저 방사 기록 조건을 저장하고 선택하세요.".to_owned(),
                        |value| format!("저장한 NF2FF 주파수 {value} · 직접 포트 표본이 필요합니다."));
                    pane.when(show_basis, |pane| pane.child(label("solver-loss-basis-nf2ff", basis)))
                        .when(residual_error.is_none(), |pane|
                            pane.child(label("solver-loss-range", "최대 상대 잔차는 0.0001~0.1 범위의 비율입니다.".to_owned())))
                        .child(input("solver-loss-input", 1, &self.residual, &self.residual_focus,
                            residual_error))
                        .child(label("solver-loss-support", "현재 PCB 해석은 독립 손실 적분을 지원하지 않습니다. 기록을 켜면 해석 준비가 차단됩니다.".to_owned())
                            .text_color(rgb(0x85450b)).bg(rgb(0xfff6e6)).p_2())
                }))
            .children(self.notice(Location::General, error))
            .child(div().id(format!("solver-loss-actions-{command}")).flex().flex_wrap().gap_2()
                .child(self.actions[0].track(control("solver-loss-apply", "새 독립 손실 조건 적용", 38)
                    .on_click(cx.listener(move |view, _, window, cx|
                    {
                        if current(view)
                        {
                            view.apply_loss_draft(window, cx);
                        }
                    }))))
                .child(self.actions[1].track(control("solver-loss-cancel", "취소", 39)
                    .on_click(cx.listener(move |view, _, window, cx|
                    {
                        if current(view)
                        {
                            view.cancel_loss_draft(window, cx);
                        }
                    })))))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
            {
                if event.keystroke.key == "escape" && current(view)
                    && view.conditions.as_ref().and_then(|view| view.loss_draft.as_ref())
                    .is_some_and(|draft| !draft.composing(cx))
                {
                    view.cancel_loss_draft(window, cx);
                    cx.stop_propagation();
                }
            }))
    }
}
