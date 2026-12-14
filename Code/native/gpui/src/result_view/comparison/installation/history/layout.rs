//! @brief 설치 비교에서 고정한 두 실행에만 과거 기록 명령을 연결한다.

use super::{ComparisonView, InstallationComparison, Section, Selection, Workspace, control, readings, status};
use gpui::{Context, Div, Role, div, prelude::*, rgb};
use uuid::Uuid;

impl ComparisonView
{
    /// @brief 고정 실행과 화면 세대가 유효한 경우에만 새 위치로 이동한다.
    pub(super) fn history_button(&self, id: &'static str, label: &'static str, index: usize,
        request: Selection, focus: usize, cx: &mut Context<Workspace>) -> Div
    {
        let state = &self.installation;
        let active = index < 2 && state.section == Section::History && state.history.selection.side == index;
        let button = control(id, label, 49 + index as isize)
            .when(active, |button| button.aria_label(format!("{label} · 선택됨"))
                .bg(rgb(0xe5eefc)).border_color(rgb(0x1464ce)));
        state.history.focus[index].track_section(self.page_command(button, cx, move |view, project|
        {
            Some(view.comparison.read_history(project, request, focus))
        }))
    }

    /// @brief 실행을 전환하면 앞 실행의 목표와 회로망 행 번호를 새 실행에 가져가지 않는다.
    pub(in crate::result_view::comparison::installation) fn history_actions(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut bar = div().flex().flex_wrap().items_center().gap_1();
        for (side, (id, label)) in [("installation-history-a", "A 기록"), ("installation-history-b", "B 기록")]
            .into_iter().enumerate()
        {
            let request = Selection { side, ..Selection::default() };
            bar = bar.child(self.history_button(id, label, side, request, side, cx));
        }
        if self.installation.section == Section::History
        {
            let button = control("installation-history-back", "관측표로", 51);
            let back = self.page_command(button, cx, |view, _|
            {
                let comparison = &mut view.comparison;
                comparison.pages.generation = Uuid::new_v4();
                let state = &mut comparison.installation;
                state.section = Section::Observations;
                let side = state.history.selection.side;
                state.history.reset();
                Some(state.history.focus[side].handle())
            });
            bar = bar.child(self.installation.history.focus[2].track_section(back));
        }
        bar
    }

    pub(in crate::result_view::comparison::installation) fn history_panel(&self,
        report: &InstallationComparison, mut line: Div, cx: &mut Context<Workspace>) -> Div
    {
        let state = &self.installation;
        let request = state.history.selection;
        if request.page.is_some() && let Some(Ok(record)) = &state.history.record
        {
            return self.history_targets(record, cx);
        }
        if !report.common.is_empty()
        {
            let frequency = readings::frequency(report, state.index);
            line = line.child(status("installation-frequency", format!("방사 {frequency}")));
        }
        let panel = div().w_full().min_w_0().flex().flex_col().gap_2()
            .when(!report.common.is_empty(), |panel| panel.child(line))
            .child(self.history_actions(cx));
        match &state.history.record
        {
            Some(Ok(record)) => panel.child(self.history_sample(record, !report.common.is_empty(), cx))
                .child(self.history_targets(record, cx)),
            Some(Err(error)) =>
            {
                let side = ["A", "B"][request.side];
                let text = format!("{side}의 계산 기록과 목표 평가 원본을 확인한 뒤 다시 읽으세요. {error}");
                let alert = div().id("installation-history-error").accessibility_id("installation-history-error")
                    .role(Role::Alert).aria_label(text.clone()).p_2().bg(rgb(0xffefed)).text_color(rgb(0x91251e)).child(text);
                panel.child(alert).child(self.history_button("installation-history-retry", "기록 다시 읽기",
                    11, request, request.page.map_or(request.side, |_| 8), cx))
            }
            None => panel,
        }
    }
}
