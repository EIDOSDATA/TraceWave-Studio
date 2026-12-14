//! @brief 실제 기록과 좌표가 일치할 때만 설치 비교의 단면 조작을 제공한다.

use super::{ComparisonView, METRICS, PLANES, Workspace, columns, control, readings};
use crate::result_view::status;
use gpui::{Context, Div, Role, div, prelude::*, rgb};
use tracewave_core::InstallationComparison;
use uuid::Uuid;

impl ComparisonView
{
    /// @brief 관측표의 공통 주파수와 같은 위치에서 준비된 방사 패턴만 표시한다.
    pub(in crate::result_view::comparison::installation) fn cut_panel(&self,
        report: &InstallationComparison, line: Div, cx: &mut Context<Workspace>) -> Div
    {
        let state = &self.installation;
        let cuts = &state.cuts;
        let panel = div().flex().flex_col().gap_2().w_full().min_w_0();
        if report.common.is_empty() || report.same_coordinates != Some(true)
        {
            let reason = if report.common.is_empty()
            {
                readings::unavailable(report)
            }
            else
            {
                "원점, 반경 또는 기록 각도가 다르거나 빠져 있어 두 단면을 겹칠 수 없습니다.".to_owned()
            };
            return panel.child(status("installation-cut-unavailable", reason).p_2().bg(rgb(0xfff6e6)))
                .child(status("installation-cut-action",
                    "방사 좌표를 확인하고 같은 좌표와 주파수에서 방사를 기록한 두 실행을 선택하세요.".to_owned()));
        }
        let title = readings::frequency(report, state.index);
        let panel = panel.child(line.child(status("installation-frequency", title).text_color(rgb(0x20344c))));
        let pair = match &cuts.data
        {
            Some(Ok(pair)) => pair,
            Some(Err(error)) =>
            {
                let retry = control("installation-cut-retry", "단면 다시 읽기", 49);
                let retry = self.page_command(retry, cx, |view, project|
                {
                    let comparison = &mut view.comparison;
                    comparison.pages.generation = Uuid::new_v4();
                    let state = &mut comparison.installation;
                    Some(state.refresh_cut(project).unwrap_or_else(|| state.tabs[3].handle()))
                });
                let message = format!("두 실행의 원본을 복구한 뒤 단면을 다시 읽으세요. {error}");
                let alert = div().id("installation-cut-error").accessibility_id("installation-cut-error")
                    .role(Role::Alert).aria_label(message.clone()).p_2().bg(rgb(0xffefed))
                    .text_color(rgb(0x91251e)).child(message);
                return panel.child(alert).child(cuts.retry.track_section(retry));
            }
            None => return panel,
        };
        let available = columns(&pair[0].phi_deg);
        let mut bar = div().flex().items_center().flex_wrap().gap_1();
        for (index, (id, label, _)) in METRICS.into_iter().enumerate()
        {
            let button = control(id, label, 49 + index as isize)
                .when(index == cuts.metric, |button| button.aria_label(format!("{label} · 선택됨"))
                    .bg(rgb(0xe5eefc)).border_color(rgb(0x1464ce)));
            let action = self.page_command(button, cx, move |view, project|
            {
                let comparison = &mut view.comparison;
                comparison.pages.generation = Uuid::new_v4();
                let state = &mut comparison.installation;
                state.cuts.metric = index;
                Some(state.refresh_cut(project).unwrap_or_else(|| state.cuts.metrics[index].handle()))
            });
            bar = bar.child(cuts.metrics[index].track_section(action));
        }
        for (index, (id, label, _)) in PLANES.into_iter().enumerate()
        {
            if available[index].is_none()
            {
                bar = bar.child(status(format!("{id}-missing"), format!("{label} 미기록")));
                continue;
            }
            let button = control(id, label, 52 + index as isize)
                .when(index == cuts.plane, |button| button.aria_label(format!("{label} · 선택됨"))
                    .bg(rgb(0xe5eefc)).border_color(rgb(0x1464ce)));
            let action = self.page_command(button, cx, move |view, project|
            {
                let comparison = &mut view.comparison;
                comparison.pages.generation = Uuid::new_v4();
                let state = &mut comparison.installation;
                state.cuts.plane = index;
                Some(state.refresh_cut(project).unwrap_or_else(|| state.cuts.planes[index].handle()))
            });
            bar = bar.child(cuts.planes[index].track_section(action));
        }
        let Some(column) = available[cuts.plane] else
        {
            return panel.child(bar).child(status("installation-cut-planes",
                "φ 0° 또는 90°를 기록한 해석을 선택하세요. 다른 방위각으로 대체하지 않습니다.".to_owned()));
        };
        panel.child(bar).child(cuts.plot(pair, column, self.pages.generation, cx))
    }
}
