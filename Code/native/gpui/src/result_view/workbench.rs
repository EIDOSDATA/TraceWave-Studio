//! @brief 네트워크 결과의 원본 목록, 작업 탭과 봉인 조건을 창의 유효 폭에 맞춰 배치한다.

use super::{ResultView, Tab, Workspace, control, section_title};
use gpui::{AccessibleAction, Context, Div, FocusHandle, FontWeight, Pixels, Role, Stateful, Window, div, prelude::*, px, rgb};
use serde_json::Value;
use std::rc::Rc;
use tracewave_core::Project;

/// @brief 원본 식별자와 봉인한 자료가 모두 같을 때만 채널과 마커를 재사용한다.
pub(super) fn same_result(prior: &Value, current: &Value) -> bool
{
    prior["source"].is_object() && prior["source"] == current["source"]
        && prior["pin"]["identity_hash"].is_string() && prior["pin"]["dataset_sha256"].is_string()
        && prior["pin"] == current["pin"]
}

/// @brief 표시 이름과 무관하게 고정한 원본과 관측 조건별로 접근성 명령을 구분한다.
pub(super) fn command_group(detail: &Value, context: &str) -> String
{
    format!("result-{context}-{}-{}", detail["source"], detail["pin"])
}

/// @brief 차트 영역이 좁아지면 원본과 속성을 본문 위아래에 이어 놓는다.
pub(super) fn side_widths(width: Pixels) -> Option<(Pixels, Pixels)>
{
    if width >= px(1180.)
    {
        Some((px(248.), px(260.)))
    }
    else if width >= px(920.)
    {
        Some((px(196.), px(206.)))
    }
    else
    {
        None
    }
}

impl ResultView
{
    /// @brief 결과 편집 대화상자와 다른 분석 탭의 기존 동작을 유지한다.
    pub(crate) fn render_workspace(
        &self, project: &Project, content: Stateful<Div>, width: Pixels, cx: &mut Context<Workspace>,
    ) -> Stateful<Div>
    {
        if let Some(dialog) = self.transform.dialog(cx)
        {
            return content.child(dialog);
        }
        if let Some(dialog) = self.sweep.dialog(cx)
        {
            return content.child(dialog);
        }
        if self.tab == Tab::Compare && let Some(report) = self.comparison.report.render(cx)
        {
            return content.child(report);
        }
        if self.tab == Tab::Targets && let Some(editor) = self.target_assessment.editor(cx)
        {
            return content.child(editor);
        }
        let workbench = div().id("results-workbench").flex().flex_col().flex_1().min_h_0().w_full()
            .child(self.tabs(cx).flex_none().w_full().bg(rgb(0xffffff))
                .px_2().py_1().border_b_1().border_color(rgb(0xd5deea)));
        let workbench = if self.tab == Tab::Field && !self.detail.is_null()
        {
            workbench.children(self.field.toolbar(cx))
        }
        else
        {
            workbench
        };
        if !self.docked()
        {
            return workbench.child(content.child(self.related_views(project, cx)));
        }
        let sides = side_widths(width);
        let reversed = sides.is_some() && crate::preferences::layout(cx).reverse_results();
        let empty = self.displayed_detail().is_null() && matches!(self.tab,
            Tab::Network | Tab::Smith | Tab::Power | Tab::Pattern | Tab::Polarization | Tab::Field);
        let unrecorded = self.tab == Tab::Polarization && self.metrics["status"] == "unavailable";
        let compact = (empty || unrecorded) && sides.is_none();
        let sources = div().id("results-source-panel").accessibility_id("results-source-panel")
            .role(Role::Group).min_h_0().flex_none().bg(rgb(0xffffff))
            .when(reversed, |panel| panel.border_l_1()).when(!reversed, |panel| panel.border_r_1())
            .border_color(rgb(0xd5deea)).overflow_y_scroll();
        let sources = if self.tab == Tab::Studies
        {
            sources.aria_label("수렴 연구 선택").track_scroll(self.study.list_scroll()).child(self.study.render_list(cx))
        }
        else if self.tab == Tab::Matching
        {
            sources.aria_label("저장된 정합 회로 선택").track_scroll(self.matching.list_scroll()).child(self.matching.render_list(cx))
        }
        else
        {
            sources.aria_label("결과 원본 선택").track_scroll(&self.source_list.scroll).child(self.sources(compact, cx))
        };
        let conditions = div().id("results-properties").accessibility_id("results-properties")
            .role(Role::Group).aria_label("결과 속성").flex_none().bg(rgb(0xffffff))
            .when(reversed, |panel| panel.border_r_1()).when(!reversed, |panel| panel.border_l_1())
            .border_color(rgb(0xd5deea))
            .child(div().px_3().py_2().text_sm().font_weight(FontWeight::SEMIBOLD)
                .bg(rgb(0xf4f7fb)).text_color(rgb(0x526981)).child("속성"))
            .child(self.properties(project));
        // 좁은 창에서 선택 전에는 고정 탭이 분석 종류를 표시하므로 같은 제목을 한 번 더 쌓지 않는다.
        let result = if empty && compact { self.unselected(project, true, cx) } else { self.result(project, cx) };
        let body = div().w_full().min_w_0().flex().flex_col().gap_2()
            .when(empty && sides.is_some(), |body| body.flex_grow(1.))
            .child(result)
            .when_some(self.error.as_ref().filter(|_| !empty), |body, error|
            {
                body.child(error_notice(error))
            });
        let content = content.bg(rgb(0xffffff)).text_sm().px_3().py_2();
        if let Some((left, right)) = sides
        {
            return workbench.child(div().flex().flex_1().min_h_0().w_full()
                .when(reversed, |row| row.flex_row_reverse())
                .child(sources.w(left)).child(content.child(body)).child(conditions.w(right).overflow_y_scroll()));
        }
        workbench.child(content.child(sources.w_full().max_h(stacked_source_height(compact))).child(body).child(conditions.w_full()))
    }

    /// @brief 분석 탭에서 제공하는 속성만 작업대의 속성 패널에 표시한다.
    pub(super) fn docked(&self) -> bool
    {
        matches!(self.tab, Tab::Network | Tab::Smith | Tab::Power | Tab::Targets | Tab::Pattern
            | Tab::Polarization | Tab::Field | Tab::Advanced | Tab::Compare | Tab::Import | Tab::Studies)
            || (self.tab == Tab::Matching && self.matching.docked())
            || self.tab == Tab::Measurement
    }

    fn properties(&self, project: &Project) -> Div
    {
        if self.tab == Tab::Matching
        {
            return self.matching.properties();
        }
        if self.tab == Tab::Studies
        {
            return self.study.properties(project);
        }
        if self.tab == Tab::Measurement
        {
            return self.measurement.properties();
        }
        if self.tab == Tab::Import
        {
            return self.import.properties(project, self.measurement.has_import_draft());
        }
        if self.tab == Tab::Compare
        {
            return self.comparison.properties();
        }
        if self.tab == Tab::Advanced
        {
            return self.advanced.properties(&self.detail);
        }
        if let Some(visit) = &self.visit
        {
            return visit.properties(self.source_identity());
        }
        if self.detail.is_null()
        {
            return self.empty_properties();
        }
        match self.tab
        {
            Tab::Network => self.network.properties(&self.detail, self.source_identity()),
            Tab::Smith => self.smith.properties(&self.detail, self.source_identity()),
            Tab::Power => self.power.properties(self),
            Tab::Targets => self.target_assessment.properties(&self.detail, self.source_identity()),
            Tab::Pattern => self.pattern.properties(self),
            Tab::Polarization => self.radiation.properties(self),
            Tab::Field => self.field.properties(&self.detail, self.source_identity()),
            _ => self.source_identity(),
        }
    }

    /// @brief 목록에서 현재 원본을 찾을 수 없으면 첫 번째 선택 가능 항목으로 이동한다.
    pub(super) fn heading(&self, title: &'static str, cx: &mut Context<Workspace>) -> Div
    {
        let origin = self.displayed_origins().selected(self.displayed_detail()).filter(|_| matches!(self.tab,
            Tab::Network | Tab::Smith | Tab::Power | Tab::Pattern | Tab::Polarization | Tab::Field));
        div().flex().flex_wrap().gap_2().items_center().justify_between()
            .child(section_title(title))
            .when_some(origin, |bar, item| bar.child(super::rf::banner(item)))
            .when(self.docked() && !matches!(self.tab, Tab::Import | Tab::Studies | Tab::Matching) && self.displayed_detail().is_object(), |bar|
            {
                let button = control("network-change-source", "다른 결과 선택", 20);
                bar.child(self.source_list.change.track(command(button, cx, |view, _| Some(view.source_focus()))))
            })
    }

    /// @brief 탭으로 초점만 옮길 때는 활성 원본과 분석 종류를 보존한다.
    pub(super) fn tabs(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let tabs = [("results-tab-network", "네트워크", Tab::Network),
            ("results-tab-smith", "Smith", Tab::Smith),
            ("results-tab-power", "전력과 손실", Tab::Power),
            ("results-tab-polarization", "편파 수치표", Tab::Polarization),
            ("results-tab-pattern", "방사 패턴", Tab::Pattern),
            ("results-tab-field", "필드", Tab::Field),
            ("results-tab-compare", "비교", Tab::Compare),
            ("results-tab-studies", "수렴 연구", Tab::Studies),
            ("results-tab-import", "가져오기", Tab::Import),
            ("results-tab-measurement", "측정 기록", Tab::Measurement),
            ("results-tab-targets", "목표 평가", Tab::Targets),
            ("results-tab-advanced", "고급 분석", Tab::Advanced),
            ("results-tab-matching", "외부 정합망", Tab::Matching),
            ("results-tab-sweep", "설계 스윕", Tab::Sweep)];
        div().id("results-view-tabs").accessibility_id("results-view-tabs").role(Role::TabList)
            .aria_label("결과 분석").tab_group().tab_index(18).flex().flex_wrap().gap(px(1.))
            .children(tabs.into_iter().enumerate().map(|(index, (id, text, tab))|
            {
                let selected = self.tab == tab;
                let button = control(id, text, index as isize).role(Role::Tab).aria_selected(selected)
                    .rounded(px(0.)).text_size(px(13.)).px_1().bg(rgb(0xffffff))
                    .border_0().border_b_2().border_color(rgb(0xffffff))
                    .focus(|style| style.bg(rgb(0xe7f1ff)).border_color(rgb(0x20344c)))
                    .when(selected, |button| button.bg(rgb(0xe5eefc)).text_color(rgb(0x1157b3))
                        .font_weight(FontWeight::SEMIBOLD).border_color(rgb(0x1464ce)))
                    .when(tab == Tab::Studies, |button| button.track_focus(self.study.tab_focus()))
                    .when(tab == Tab::Sweep, |button| button.track_focus(self.sweep.tab_focus()));
                command(button, cx, move |view, project|
                {
                    if view.visit.is_some() && tab == Tab::Network
                    {
                        return None;
                    }
                    let back = view.leave_curve();
                    if view.tab != tab
                    {
                        view.empty.renew_controls();
                        view.export.reset();
                    }
                    view.tab = tab;
                    if tab == Tab::Compare && back.is_some()
                    {
                        return back;
                    }
                    view.load_view(project);
                    view.chart_handle()
                })
            }))
    }

    /// @brief 선택한 원본의 차트가 실제로 표시될 때만 차트에 초점을 넘긴다.
    pub(super) fn chart_handle(&self) -> Option<FocusHandle>
    {
        match self.tab
        {
            Tab::Network => self.network.chart_handle(),
            Tab::Smith => self.smith.chart_handle(),
            Tab::Power => self.power.focus_handle(self),
            Tab::Targets => self.target_assessment.entry_handle(),
            Tab::Pattern => self.pattern.focus_handle(self),
            Tab::Polarization => self.radiation.table_handle(),
            Tab::Field => self.field.chart_handle(),
            Tab::Advanced => Some(self.advanced.entry_handle()),
            Tab::Compare => self.comparison.entry_handle(&self.detail),
            Tab::Import if self.measurement.has_import_draft() => self.measurement.resume_handle(),
            Tab::Import => self.import.entry_handle(),
            Tab::Measurement => self.measurement.entry_handle(),
            Tab::Matching if !self.matching.has_draft() => Some(self.matching.page_focus()),
            Tab::Studies => Some(self.study.entry_handle()),
            _ => None,
        }
    }
}

/// @brief 원본을 고르기 전과 편파 미기록 상태에는 목록의 선택 행과 상태·복구 안내를 같은 본문 안에 둔다.
fn stacked_source_height(compact: bool) -> Pixels
{
    px(if compact { 116. } else { 192. })
}

/// @brief 선택 오류는 빈 상태의 안내와 함께, 나머지 분석 오류는 결과 다음에 한 번만 표시한다.
pub(super) fn error_notice(error: &str) -> Stateful<Div>
{
    div().id("results-error").accessibility_id("results-error").role(Role::Alert)
        .aria_label(error.to_owned()).p_2().bg(rgb(0xffefed)).text_color(rgb(0x91251e)).child(error.to_owned())
}

/// @brief 가려진 버튼의 접근성 실행도 포인터와 같은 결과 조회와 초점 복귀를 거친다.
pub(super) fn command(
    button: Stateful<Div>, cx: &mut Context<Workspace>,
    handler: impl Fn(&mut ResultView, &Project) -> Option<FocusHandle> + 'static,
) -> Stateful<Div>
{
    invoke(button, cx, move |workspace, window, cx|
    {
        if let Some(focus) = workspace.update_results(&handler).flatten()
        {
            focus.focus(window, cx);
        }
        cx.notify();
    })
}

/// @brief 결과 화면의 마우스와 접근성 실행을 같은 창 및 선택 검증 경로에 연결한다.
pub(super) fn invoke(
    button: Stateful<Div>, cx: &mut Context<Workspace>,
    handler: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> Stateful<Div>
{
    let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx| handler(workspace, window, cx)));
    let click = activate.clone();
    button.on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
}

#[cfg(test)]
mod tests
{
    use super::{px, same_result, side_widths, stacked_source_height};
    use serde_json::json;

    /// @brief 자료 해시가 같아도 다른 실행과 다른 개정의 결과에는 고정 마커를 넘기지 않는다.
    #[test]
    fn selection_reuses_only_the_same_source_and_pin()
    {
        let original = json!({"source":{"kind":"solver","artifact_id":"A"},
            "pin":{"identity_hash":"initial","dataset_sha256":"data"}});
        let mut selected = original.clone();
        selected["label"] = json!("새 목록 제목");
        assert!(same_result(&original, &selected));
        for (key, value) in [("/source/artifact_id", "B"), ("/pin/identity_hash", "revision"), ("/pin/dataset_sha256", "data2")]
        {
            let mut changed = original.clone();
            *changed.pointer_mut(key).unwrap() = json!(value);
            assert!(!same_result(&original, &changed));
        }
        assert!(!same_result(&json!({}), &json!({})));
    }

    /// @brief 같은 자료를 다른 여기에서 조회하거나 같은 실행의 개정이 바뀌면 이전 명령을 넘기지 않는다.
    #[test]
    fn commands_follow_pinned_source_and_context()
    {
        use super::command_group;
        let mut detail = json!({"source":{"artifact_id":"A"}, "pin":{"identity_hash":"r1","dataset_sha256":"s1"}});
        let key = command_group(&detail, "network-0-0");
        detail["label"] = json!("표시명");
        assert_eq!(key, command_group(&detail, "network-0-0"));
        assert_ne!(key, command_group(&detail, "network-0-1"));
        for path in ["/source/artifact_id", "/pin/identity_hash", "/pin/dataset_sha256"]
        {
            let mut other = detail.clone();
            *other.pointer_mut(path).unwrap() = json!("other");
            assert_ne!(key, command_group(&other, "network-0-0"));
        }
    }

    /// @brief 두 패널이 표시될 때는 중앙 차트와 두 축에 최소 폭을 남긴다.
    #[test]
    fn result_side_panels_leave_space_for_the_plot()
    {
        assert!(side_widths(px(900.)).is_none());
        for width in [920., 960., 1179., 1180., 1366., 1920.]
        {
            let (left, right) = side_widths(px(width)).unwrap();
            assert!(px(width) - left - right >= px(510.));
        }
    }

    /// @brief 작은 창의 144 DPI와 앱 125%에서 원본 두 줄과 누락 상태·조치·오류를 함께 표시한다.
    #[test]
    fn stacked_missing_source_keeps_the_row_and_recovery_visible()
    {
        let list = stacked_source_height(true) * 1.5;
        // 두 줄 원본 94, 위아래 스크롤 여유 각 9. 본문은 고정 탭과 작업 도크 사이의 389픽셀이다.
        assert!(list >= px(94. + 2. * 9.));
        let prompt = px(15. + 15. + 8. + 55. + 8. + 42. + 8. + 57.);
        assert!(list + prompt <= px(389.));
        assert!(stacked_source_height(false) * 1.5 + prompt > px(389.));
    }

    /// @brief 과거 실행에 방사 편파가 없으면 원본 두 줄과 화면 제목, 미기록 이유와 조치가 도크 위에 남는다.
    #[test]
    fn stacked_polarization_source_keeps_the_missing_record_notice_visible()
    {
        let header_and_notice = px(9. + 15. + 58. + 15. + 91.);
        let list = stacked_source_height(true) * 1.5;
        assert!(list >= px(94. + 2. * 9.));
        assert!(list + header_and_notice <= px(389.));
        assert!(stacked_source_height(false) * 1.5 + header_and_notice > px(389.));
    }

    /// @brief 빈 프로젝트에는 가져오기와 해석 검토 단추가 함께 들어가며 차트가 열리면 기존 높이를 쓴다.
    #[test]
    fn stacked_first_visit_shows_both_actions_before_import()
    {
        let list = stacked_source_height(true) * 1.5;
        let actions = px(15. + 15. + 8. + 55. + 8. + 42. + 8. + 58.);
        assert!(list + actions <= px(455.));
        assert_eq!(stacked_source_height(false), px(192.));
    }
}
