//! @brief 저장 설계의 실행 전 입력과 네이티브 지원 범위를 같은 개정에서 검토한다.

use super::{ConditionsView, MeshPreview, Pane, Workspace, control, label, mesh_preview::blockers, mesh_review, rows,
    section_title, shown, table_with_spans, text, uuid};
use crate::workspace::{scroll_focus, solver_run::SolverExecution};
use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, SharedString, Subscription, Window, div, prelude::*, px, rgb};
use serde_json::Value;

pub(super) struct InputReview
{
    page: ReviewPage,
    heading: FocusHandle,
    report: FocusHandle,
    materials: FocusHandle,
    plot: FocusHandle,
    resources: FocusHandle,
    report_anchor: ScrollAnchor,
    materials_anchor: ScrollAnchor,
    plot_anchor: ScrollAnchor,
    resources_anchor: ScrollAnchor,
    _scroll: [Subscription; 4],
}

#[derive(Clone, Copy, PartialEq)]
enum ReviewPage
{
    Input,
    Mesh,
}

impl ReviewPage
{
    fn heading(self) -> &'static str
    {
        match self
        {
            Self::Input => "해석 실행 전 검토",
            Self::Mesh => "메시와 자원",
        }
    }
}

impl InputReview
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let heading = cx.focus_handle().tab_index(30).tab_stop(true);
        let report = cx.focus_handle().tab_index(34).tab_stop(true);
        let materials = cx.focus_handle().tab_index(35).tab_stop(true);
        let plot = cx.focus_handle().tab_index(36).tab_stop(true);
        let resources = cx.focus_handle().tab_index(37).tab_stop(true);
        let report_anchor = ScrollAnchor::for_handle(scroll.clone());
        let materials_anchor = ScrollAnchor::for_handle(scroll.clone());
        let plot_anchor = ScrollAnchor::for_handle(scroll.clone());
        let resources_anchor = ScrollAnchor::for_handle(scroll.clone());
        let reveal = [
            scroll_focus(&report, &report_anchor, window, cx),
            scroll_focus(&materials, &materials_anchor, window, cx),
            scroll_focus(&plot, &plot_anchor, window, cx),
            scroll_focus(&resources, &resources_anchor, window, cx),
        ];
        Self { page: ReviewPage::Input, heading, report, materials, plot, resources, report_anchor, materials_anchor,
            plot_anchor, resources_anchor, _scroll: reveal }
    }

    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.heading.focus(window, cx);
    }

    fn tabs(&self, cx: &mut Context<Workspace>) -> Div
    {
        let pages = [("solver-review-input-tab", "입력 검사", ReviewPage::Input),
            ("solver-review-mesh-tab", "메시 / 자원", ReviewPage::Mesh)];
        div().child(div().id("solver-review-tabs").accessibility_id("solver-review-tabs").role(Role::TabList)
            .aria_label("해석 실행 전 검토 탭").flex().gap_2().children(pages.into_iter().enumerate().map(|(index, (id, label, page))| {
                let selected = self.page == page;
                control(id, label, 28 + index as isize).role(Role::Tab).aria_selected(selected)
                    .when(selected, |control| control.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        if let Some(conditions) = view.conditions.as_mut()
                        {
                            conditions.review.page = page;
                            view.scroll.set_offset(Default::default());
                            conditions.review.focus(window, cx);
                            cx.notify();
                        }
                    }))
            })))
    }

    fn mesh(&self, report: &Value, cx: &mut Context<Workspace>) -> Div
    {
        div().flex().flex_col().gap_2()
            .child(div().flex().gap_3()
                .child(div().id("solver-review-mesh-plot-focus").accessibility_id("solver-review-mesh-plot-focus")
                    .role(Role::Group).aria_label("계산 격자와 형상").track_focus(&self.plot)
                    .anchor_scroll(Some(self.plot_anchor.clone())).min_w_0().flex_1().child(mesh_review::plot(report)))
                .child(mesh_review::features(report)))
            .child(div().id("solver-review-mesh-resources-focus").accessibility_id("solver-review-mesh-resources-focus")
                .role(Role::Group).aria_label("해석 자원과 세부 격자").track_focus(&self.resources)
                .anchor_scroll(Some(self.resources_anchor.clone())).child(mesh_review::resources(report)))
            .child(control("solver-review-mesh-detail", "축별 격자와 경계 열기", 38)
                .on_click(cx.listener(|view, _, window, cx| {
                    if let Some(conditions) = view.conditions.as_mut()
                    {
                        conditions.section = super::Section::Grid;
                    }
                    view.open_solver_conditions(window, cx);
                })))
    }
}

impl ConditionsView
{
    /// @brief 실행 준비와 구분한 입력 검사, 실제 지원 범위와 출처를 보여 준다.
    pub(in crate::workspace) fn render_solver_review(&self, project_name: &SharedString, saved_is_current: bool,
        execution: Option<&SolverExecution>, cx: &mut Context<Workspace>) -> Div
    {
        let current = self.revision().zip(self.selected);
        let condition = rows(&self.report["saved"]).iter().find(|row| uuid(&row["id"]) == self.selected && self.selected.is_some());
        let preview = self.preview.as_ref().filter(|_| saved_is_current && current.is_some());
        let report = match preview
        {
            Some(MeshPreview::Ready { report, .. }) => Some(report),
            _ => None,
        };
        let checked = report.filter(|report| report["model"].is_object() && report["desktop_scope"].is_object());
        let heading = self.review.page.heading();
        let mesh = self.review.page == ReviewPage::Mesh;
        let panel = div().flex().flex_col().gap_2()
            .child(self.review.tabs(cx))
            .child(div().id("solver-input-heading").accessibility_id("solver-input-heading").role(Role::Group)
                .aria_label(heading).track_focus(&self.review.heading).child(section_title(heading)))
            .child(div().flex().flex_wrap().gap_2()
                .when(saved_is_current && current.is_some(), |bar| {
                    bar.child(control("solver-input-check", "현재 입력 검사", 31)
                        .on_click(cx.listener(|view, _, _, cx| view.start_solver_mesh_preview(cx))))
                })
                .child(control("solver-input-conditions", "해석 조건 입력", 32)
                    .on_click(cx.listener(|view, _, window, cx| view.open_solver_conditions(window, cx))))
                .when(saved_is_current && current.is_some(), |bar| {
                    bar.child(control("solver-input-study", "새 격자 연구", 39)
                        .on_click(cx.listener(|view, _, window, cx| view.open_grid_study(window, cx))))
                })
                .child(control("solver-input-study-progress", "연구 진행", 40)
                    .on_click(cx.listener(|view, _, window, cx| view.open_study_progress(None, window, cx))))
                .when(checked.is_some() && !mesh, |bar| {
                    bar.child(control("solver-input-ports", "급전 정의 열기", 33)
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.pane = Pane::Design;
                            view.open_saved_ports(window, cx);
                        })))
                }));
        if mesh
        {
            return match checked
            {
                Some(report) => panel.child(self.review.mesh(report, cx)),
                None if current.is_some() && saved_is_current && preview.is_none() => panel.child(
                    review_message("solver-review-mesh-waiting", Role::Status, "현재 입력 검사 뒤 계산 격자와 자원을 볼 수 있습니다.".to_owned())),
                None => panel.child(self.input_overview(None, condition, preview, saved_is_current)),
            };
        }
        let summary = self.input_overview(checked, condition, preview, saved_is_current);
        let right = input_source(project_name, self.report["revision_id"].as_str(), checked);
        let panel = panel.child(div().flex().gap_3()
            .child(div().min_w_0().flex_1().child(summary)).child(right));
        let allowed = checked.and(current);
        panel.when(allowed.is_some() || execution.is_some(), |panel| panel.child(self.preparation.render(allowed, execution, cx)))
    }

    fn input_overview(&self, checked: Option<&Value>, condition: Option<&Value>, preview: Option<&MeshPreview>,
        saved_is_current: bool) -> Div
    {
        let mut pane = div().flex().flex_col().gap_2();
        if let Some(error) = self.error.as_deref()
        {
            return pane.child(review_message("solver-input-view-error", Role::Alert, error.to_owned()));
        }
        if !saved_is_current
        {
            return pane.child(review_message("solver-input-unsaved", Role::Status, "프로젝트를 저장한 뒤 현재 입력을 검사하십시오.".to_owned()));
        }
        let Some(condition) = condition else
        {
            return pane.child(review_message("solver-input-empty", Role::Status, "저장한 해석 조건을 먼저 선택하십시오.".to_owned()));
        };
        pane = pane.child(label("solver-input-condition", format!("선택 조건 {}", text(&condition["name"]))));
        match preview
        {
            None => pane.child(checklist(None, condition)),
            Some(MeshPreview::Running(_)) => pane.child(review_message("solver-input-working", Role::Status, "입력을 검사 중입니다.".to_owned())),
            Some(MeshPreview::Failed(reason)) =>
                pane.child(review_message("solver-input-failed", Role::Alert, reason.clone())),
            Some(MeshPreview::Ready { report: result, .. }) =>
            {
                let report = if let Some(checked) = checked
                {
                    div().flex().flex_col().gap_2()
                        .child(review_message("solver-input-ready", Role::Status, "검사 완료 · 실행용 스냅샷과 입력을 준비할 수 있습니다.".to_owned()))
                        .child(checklist(Some(checked), condition))
                        .child(div().id("solver-input-material-detail").accessibility_id("solver-input-material-detail").role(Role::Group)
                            .aria_label("실행 재료와 출처").track_focus(&self.review.materials)
                            .anchor_scroll(Some(self.review.materials_anchor.clone())).child(material_sources(checked)))
                }
                else
                {
                    div().flex().flex_col().gap_2()
                        .child(review_message("solver-input-blocked", Role::Alert, "입력 검사에서 해석이 차단됐습니다.".to_owned()))
                        .child(blockers(result, "실행 차단 입력"))
                };
                pane.child(div().id("solver-input-report").accessibility_id("solver-input-report").role(Role::Group)
                    .aria_label("실행 전 입력 검사 결과").track_focus(&self.review.report)
                    .anchor_scroll(Some(self.review.report_anchor.clone())).child(report))
            }
        }
    }
}

fn checklist(report: Option<&Value>, condition: &Value) -> Div
{
    let pending = Value::Null;
    let input = report.unwrap_or(&pending);
    let scope = &input["desktop_scope"];
    let included = rows(&input["model"]["included"]);
    let by_role = |role: &str| included.iter().filter(|row| row["role"] == role).count();
    let inspected = |text: &str| if report.is_some() { text.to_owned() } else { "검사 전".to_owned() };
    let (model, detail) = match scope["model_report"]["conductor_model"].as_str()
    {
        Some("conducting_sheet") => ("모델 근사", "도전 시트 · 등방성 유전체"),
        Some("pec") => ("모델 근사", "완전도체 · 등방성 유전체"),
        _ => ("검사 전", "저장 재료 원문"),
    };
    let output_count = ["field_probe", "radiation", "power_balance"].into_iter()
        .filter(|key| condition["settings"][key].is_object()).count();
    let data = [
        ("geometry", "기하와 층", inspected("사용 가능"), inspected(&format!("유전체 층 {}개 · 도체 {}개", by_role("dielectric"), by_role("conductor")))),
        ("ports", "급전", inspected("사용 가능"), inspected(&format!("저장 집중 급전 {}개", by_role("port")))),
        ("material", "재료 모델", model.to_owned(), detail.to_owned()),
        ("environment", "외부 환경", inspected("제외"), inspected(&format!("외부 EM 물체 없음 · 해석 제외 도형 {}개", rows(&input["model"]["excluded"]).len()))),
        ("conditions", "해석 조건", inspected("저장 조건 확인"), frequency_range(&scope["model_report"]["frequency_hz"])),
        ("budget", "출력과 예산", inspected("준비 추정"), format!("포트 응답 · 선택 기록 {}종 · 상한 {}",
            output_count, shown(&input["execution_estimate"]["plan_wall_limit_seconds"], "초"))),
    ].into_iter().map(|(key, title, state, detail)| (format!("solver-input-row-{key}"),
        vec![title.to_owned(), state, detail])).collect();
    div().child(table_with_spans("solver-input-checklist", "실행 전 입력 검사", &["검사 항목", "사용 상태", "입력 / 이유"], &[2, 2, 4], data))
}

fn input_source(project: &SharedString, revision: Option<&str>, report: Option<&Value>) -> Div
{
    let mut card = div().w(px(265.)).min_w_0().flex().flex_col().gap_2().p_3()
        .border_1().border_color(rgb(0xd0d8e3)).child(section_title("실행 입력"))
        .child(label("solver-input-source-project", format!("프로젝트 {project}")))
        .child(label("solver-input-source-revision", format!("입력 개정 {}", revision.unwrap_or("미기록"))));
    if let Some(input) = report
    {
        let runtime = &input["desktop_scope"]["runtime"];
        let ports = rows(&input["desktop_scope"]["model_report"]["port_ids"]).len();
        card = card
            .child(label("solver-input-model", format!("네이티브 PCB · 집중 급전 {ports}개")))
            .child(label("solver-input-runtime", format!("openEMS {} · CSXCAD {}", text(&runtime["openems_version"]), text(&runtime["csxcad_version"]))))
            .child(label("solver-input-runtime-profile", text(&runtime["runtime_profile"]).to_owned()))
            .child(label("solver-input-physical", "제작·실측 검증 미평가".to_owned()));
    }
    card
}

fn frequency_range(value: &Value) -> String
{
    let samples = rows(value);
    let ends = samples.first().and_then(Value::as_f64).zip(samples.last().and_then(Value::as_f64));
    ends.map_or_else(|| "검사 전".to_owned(), |(start, stop)| format!("{:.6}–{:.6} GHz · {}점", start / 1e9, stop / 1e9, samples.len()))
}

fn material_sources(report: &Value) -> Div
{
    let data = rows(&report["desktop_scope"]["materials"]).iter().enumerate().map(|(index, row)| {
        let sources = rows(&row["source_refs"]).iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" · ");
        (format!("solver-input-material-{index}"), vec![text(&row["name"]).to_owned(),
            shown(&row["epsilon_r"]["value_si"], ""), shown(&row["tan_delta"]["value_si"], ""),
            shown(&row["conductivity"]["value_si"], "S/m"), sources])
    }).collect();
    div().child(table_with_spans("solver-input-materials", "실행 재료 출처", &["재료", "상대 유전율", "손실 탄젠트", "전도도", "출처"], &[3, 2, 2, 2, 3], data))
}

fn review_message(id: &'static str, role: Role, message: String) -> gpui::Stateful<Div>
{
    div().id(id).accessibility_id(id).role(role).aria_label(message.clone()).child(message)
}

impl Workspace
{
    /// @brief 저장 조건과 같은 검사 상태로 이동하고 실제 접수는 명시 동작에 맡긴다.
    pub(in crate::workspace) fn open_solver_review(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.cancel_board_drag(cx);
        self.pane = Pane::SolverReview;
        let conditions = self.conditions.get_or_insert_with(|| Box::new(ConditionsView::new(&self.scroll, window, cx)));
        conditions.refresh(&self.project);
        self.scroll.set_offset(Default::default());
        conditions.review.focus(window, cx);
        cx.notify();
    }
}
