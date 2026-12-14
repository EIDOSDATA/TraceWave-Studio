//! @brief 왼쪽 예비 선택, 원본 A·B의 식별자와 공통 주파수 표를 분리한다.

use super::{ComparisonView, Section, Workspace, conditions, readings};
use crate::result_view::status;
use crate::workspace::{control, section_title};
use gpui::{Context, Div, Role, div, prelude::*, rgb};
use tracewave_core::InstallationComparison;
use uuid::Uuid;

impl ComparisonView
{
    /// @brief 긴 원본 이름과 개정은 속성에서 읽고, 중앙에는 실제로 대조할 조건만 둔다.
    pub(in crate::result_view::comparison) fn installation_properties(&self) -> Option<Div>
    {
        let result = self.installation.report.as_ref()?;
        let mut panel = div().w_full().min_w_0().p_2().flex().flex_col().gap_2().text_sm()
            .child(section_title("설치 비교"))
            .child(status("installation-scope", "고정한 A와 B의 입력 개정".to_owned()));
        if let Ok(report) = result
        {
            let same = report.same_coordinates;
            let text = match same
            {
                Some(true) => "원점·반경·각도 일치",
                Some(false) => "방사 좌표 다름 · 단면 중첩 불가",
                None => "방사 좌표 미기록",
            };
            let (id, summary, ready) = if self.installation.section == Section::Fields
            {
                let (message, ready) = self.installation.fields.summary();
                ("installation-field-status", message, ready)
            }
            else
            {
                ("installation-alignment", text.to_owned(), same == Some(true))
            };
            panel = panel.child(status(id, summary)
                .p_2().bg(rgb(if ready { 0xeaf3ff } else { 0xfff6e6 })));
            if self.installation.section == Section::Cuts && same == Some(true)
            {
                let record = &report.observations[0];
                let center = conditions::describe("center_m", &record["center_m"]);
                let radius = conditions::describe("radius_m", &record["radius_m"]);
                panel = panel.child(status("installation-cut-origin", format!("기록 원점\n{center}\n반경 {radius}")));
            }
        }
        for (index, side) in ["A", "B"].iter().enumerate()
        {
            let id = format!("installation-source-{index}");
            let detail = &self.original[index];
            let name = detail["label"].as_str().unwrap_or("해석 결과");
            let run = detail["source"]["artifact_id"].as_str().unwrap_or("미정");
            let revision = detail["source_revision"]["id"].as_str().unwrap_or("미정");
            panel = panel.child(status(id.clone(), format!("{side} · {name}")).p_2()
                .bg(rgb(0xf4f7fb)).text_color(rgb(0x20344c)))
                .child(status(format!("{id}-run"), format!("실행 {run}")).text_xs())
                .child(status(format!("{id}-revision"), format!("입력 개정 {revision}")).text_xs());
        }
        Some(panel.child(status("installation-validation", "계산 기록 · 실측 검증 미확립".to_owned())))
    }

    /// @brief 원래 조건표와 곡선의 상태를 유지한 채 설치 비교 전용 본문을 연다.
    pub(in crate::result_view::comparison) fn installation_panel(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let state = &self.installation;
        let result = state.report.as_ref()?;
        let back = control("installation-back", "비교표로", 41);
        let back = state.back.track_section(self.page_command(back, cx, |view, _|
        {
            let comparison = &mut view.comparison;
            comparison.pages.generation = Uuid::new_v4();
            comparison.installation.reset();
            Some(comparison.installation.open.handle())
        }));
        let mut bar = div().flex().items_center().flex_wrap().gap_1().child(back);
        let panel = div().id(format!("installation-{}", self.pages.generation)).w_full().min_w_0().flex().flex_col().gap_2();
        let report = match result
        {
            Ok(report) => report,
            Err(error) =>
            {
                let retry = control("installation-retry", "원본 다시 확인", 43);
                let retry = self.page_command(retry, cx, |view, project| Some(view.comparison.read_installation(project)));
                let message = format!("두 해석의 원본을 확인한 뒤 다시 시도하세요. {error}");
                let alert = div().id("installation-error").accessibility_id("installation-error").role(Role::Alert)
                    .aria_label(message.clone()).p_2().bg(rgb(0xffefed)).text_color(rgb(0x91251e)).child(message);
                return Some(div().child(panel.child(bar.child(state.retry.track_section(retry))).child(alert)));
            }
        };
        let actions = [
            (Section::Inputs, "installation-inputs", "설계 입력"),
            (Section::Coordinates, "installation-coordinates", "방사 좌표"),
            (Section::Observations, "installation-values", "공통 주파수"),
            (Section::Cuts, "installation-cuts", "방사 단면"),
            (Section::Fields, "installation-fields", "필드 성분"),
        ];
        for (index, (section, id, title)) in actions.into_iter().enumerate()
        {
            let active = section == state.section || (state.section == Section::History && section == Section::Observations);
            let button = control(id, title, 42 + index as isize)
                .when(active, |button| button.aria_label(format!("{title} · 선택됨"))
                    .bg(rgb(0xe5eefc)).border_color(rgb(0x1464ce)));
            bar = bar.child(state.tabs[index].track_section(self.page_command(button, cx, move |view, project|
            {
                let comparison = &mut view.comparison;
                comparison.pages.generation = Uuid::new_v4();
                comparison.installation.section = section;
                let state = &mut comparison.installation;
                let retry = if section == Section::Fields
                {
                    state.enter_fields(project)
                }
                else
                {
                    state.refresh_cut(project)
                };
                Some(retry.unwrap_or_else(|| state.tabs[index].handle()))
            })));
        }
        let body = match state.section
        {
            Section::Inputs => conditions::inputs(report),
            Section::Coordinates => conditions::coordinates(report),
            Section::Observations | Section::Cuts | Section::Fields | Section::History => self.observations(report, cx),
        };
        Some(div().child(panel.child(bar).child(body)))
    }

    fn observations(&self, report: &InstallationComparison, cx: &mut Context<Workspace>) -> Div
    {
        let state = &self.installation;
        let mut line = div().flex().items_center().flex_wrap().gap_2();
        for (index, (id, label)) in [("installation-prev", "이전 주파수"), ("installation-next", "다음 주파수")]
            .into_iter().enumerate()
        {
            let next = index == 1;
            if let Some(target) = state.destination(next)
            {
                let button = control(id, label, 47 + index as isize);
                let action = self.page_command(button, cx, move |view, project|
                {
                    let comparison = &mut view.comparison;
                    let state = &mut comparison.installation;
                    if state.destination(next) != Some(target)
                    {
                        return None;
                    }
                    comparison.pages.generation = Uuid::new_v4();
                    if state.section == Section::History
                    {
                        state.index = target;
                        let focus = if state.destination(next).is_some() { index } else { 1 - index };
                        return Some(comparison.read_history_frequency(project, focus));
                    }
                    let retry = if state.section == Section::Fields
                    {
                        state.move_fields(project, target)
                    }
                    else
                    {
                        state.index = target;
                        state.refresh_cut(project)
                    };
                    let focus = if state.destination(next).is_some() { index } else { 1 - index };
                    Some(retry.unwrap_or_else(|| state.steps[focus].handle()))
                });
                line = line.child(state.steps[index].track_section(action));
            }
        }
        if state.section == Section::Cuts
        {
            return self.cut_panel(report, line, cx);
        }
        if state.section == Section::Fields
        {
            return self.field_panel(line, cx);
        }
        if state.section == Section::History
        {
            return self.history_panel(report, line, cx);
        }
        if report.common.is_empty()
        {
            return div().w_full().flex().flex_col().gap_2()
                .child(self.history_actions(cx))
                .child(readings::panel(report, state.index, line));
        }
        readings::panel(report, state.index, line.child(self.history_actions(cx)))
    }
}
