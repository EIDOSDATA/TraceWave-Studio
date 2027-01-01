//! @brief 저장 설계의 실행 전 입력과 네이티브 지원 범위를 같은 개정에서 검토한다.

use super::{ConditionsView, MeshPreview, Pane, Workspace, control, label, mesh_preview::blockers, mesh_review, rows,
    section_title, shown, table_with_spans, text, uuid};
use super::section_tab::SectionTab;
use crate::workspace::{FocusTarget, solver_run::SolverExecution};
use gpui::{Context, Div, Role, SharedString, Window, div, prelude::*, px, rgb};
use serde_json::Value;

mod gap;
mod loss;
mod navigation;

#[cfg(test)]
mod tests;

pub(super) struct InputReview
{
    page: ReviewPage,
    input_tab: SectionTab,
    mesh_tab: SectionTab,
    heading: FocusTarget,
    check: FocusTarget,
    conditions: FocusTarget,
    ports: FocusTarget,
    report: FocusTarget,
    materials: FocusTarget,
    physical: FocusTarget,
    loss: FocusTarget,
    plot: FocusTarget,
    gaps: Vec<FocusTarget>,
    resources: FocusTarget,
    detail: FocusTarget,
    study: FocusTarget,
    progress: FocusTarget,
}

#[derive(Clone, Copy, PartialEq)]
enum ReviewPage
{
    Input,
    Mesh,
}

impl ReviewPage
{
    /// @brief 본문 아래로 내려간 실행 입력에서만 재료 다음에 검증 범위를 읽는다.
    fn focus_physical(self, stacked: bool, checked: Option<&Value>) -> bool
    {
        stacked && self == Self::Input && checked.is_some()
    }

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
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            page: ReviewPage::Input,
            input_tab: SectionTab::new("solver-review-input-tab", "입력 검사", 28, window, cx),
            mesh_tab: SectionTab::new("solver-review-mesh-tab", "격자와 자원", 29, window, cx),
            heading: FocusTarget::new(30, window, cx),
            check: FocusTarget::new(31, window, cx),
            conditions: FocusTarget::new(32, window, cx),
            ports: FocusTarget::new(33, window, cx),
            report: FocusTarget::new(34, window, cx),
            materials: FocusTarget::new(35, window, cx),
            physical: FocusTarget::new(36, window, cx),
            loss: FocusTarget::new(35, window, cx),
            plot: FocusTarget::new(36, window, cx),
            gaps: Vec::new(),
            resources: FocusTarget::new(37, window, cx),
            detail: FocusTarget::new(38, window, cx),
            study: FocusTarget::new(39, window, cx),
            progress: FocusTarget::new(40, window, cx),
        }
    }

    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.heading.focus(window, cx);
    }

    /// @brief 자원 표를 모두 읽은 뒤 축별 상세 단추와 상단 연구 명령으로 이동한다.
    fn mesh(&self, report: &Value, source: Option<gap::Source>, detail: Option<gap::Source>,
        window: &Window, cx: &mut Context<Workspace>) -> Div
    {
        let drawing = mesh_review::plot(report, window, |number, index, name, metrics|
        {
            gap::button(source, self.gaps.get(number), number, index, name, metrics, cx)
        });
        let plot = review_group("solver-review-mesh-plot-focus", "계산 격자와 형상").child(drawing);
        let resources = review_group("solver-review-mesh-resources-focus", "해석 자원과 세부 격자")
            .child(mesh_review::resources(report));
        div().flex().flex_col().gap_2()
            .child(self.plot.track_section(plot))
            .child(self.resources.track_section(resources))
            .when_some(detail, |body, source|
            {
                let action = control("solver-review-mesh-detail", "축별 격자와 경계 열기", 38)
                    .on_click(cx.listener(move |view, _, window, cx| view.open_checked_grid(source, window, cx)));
                body.child(div().id(format!("solver-review-detail-{}", source.request)).child(self.detail.track(action)))
            })
    }
}

impl ConditionsView
{
    /// @brief 실행 준비와 구분한 입력 검사, 실제 지원 범위와 출처를 보여 준다.
    pub(in crate::workspace) fn render_solver_review(&mut self, project_name: &SharedString, saved_is_current: bool,
        execution: Option<&SolverExecution>, stacked: bool, window: &mut Window, cx: &mut Context<Workspace>) -> (Div, Div)
    {
        let current = self.revision().zip(self.selected);
        let condition = rows(&self.report["saved"]).iter().find(|row| uuid(&row["id"]) == self.selected && self.selected.is_some());
        let preview = self.preview.as_ref().filter(|_| saved_is_current && current.is_some());
        let checked = checked_report(preview);
        let heading = self.review.page.heading();
        let mesh = self.review.page == ReviewPage::Mesh;
        let title = review_group("solver-input-heading", heading).child(section_title(heading));
        let panel = div().flex().flex_col().gap_3()
            .child(self.review.tabs(cx))
            .child(self.review.heading.track(title))
            .child(self.review.actions(saved_is_current && current.is_some(), checked.is_some() && !mesh, cx));
        let physical = self.review.page.focus_physical(stacked, checked).then_some(&self.review.physical);
        let right = input_source(project_name, self.report["revision_id"].as_str(), checked, physical);
        if mesh
        {
            let count = checked.map_or(0, |report|
            {
                rows(&report["mesh"]["interval_report"]["intervals"]).iter()
                    .filter(|row| row["kind"] == "feed_gap").count()
            });
            self.review.gaps.resize_with(count, || FocusTarget::new(36, window, cx));
            let body = match checked
            {
                Some(report) => return (panel.child(self.review.mesh(report, self.gap_source(), self.detail_source(), window, cx)),
                    mesh_review::features(report)),
                None if current.is_some() && saved_is_current && preview.is_none() => panel.child(
                    review_message("solver-review-mesh-waiting", Role::Status, "현재 입력 검사 뒤 계산 격자와 자원을 볼 수 있습니다.".to_owned())),
                None => panel.child(self.input_overview(None, condition, preview, saved_is_current, cx)),
            };
            return (body, right);
        }
        let summary = self.input_overview(checked, condition, preview, saved_is_current, cx);
        let panel = panel.child(summary);
        let allowed = checked.and(current);
        let body = panel.when(allowed.is_some() || execution.is_some(), |panel| panel.child(self.preparation.render(allowed, execution, cx)));
        (body, right)
    }

    fn input_overview(&self, checked: Option<&Value>, condition: Option<&Value>, preview: Option<&MeshPreview>,
        saved_is_current: bool, cx: &mut Context<Workspace>) -> Div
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
                    let materials = review_group("solver-input-material-detail", "실행 재료와 출처")
                        .child(material_sources(checked));
                    div().flex().flex_col().gap_2()
                        .child(review_message("solver-input-ready", Role::Status, "검사 완료 · 실행용 스냅샷과 입력을 준비할 수 있습니다.".to_owned()))
                        .children(super::output_review::time_warning(checked, "solver-input-time-review"))
                        .child(checklist(Some(checked), condition))
                        .child(self.review.materials.track_section(materials))
                }
                else
                {
                    div().flex().flex_col().gap_2()
                        .child(review_message("solver-input-blocked", Role::Alert, "입력 검사에서 해석이 차단됐습니다.".to_owned()))
                        .children(self.loss_action(cx))
                        .child(blockers(result, "실행 차단 입력"))
                };
                let group = review_group("solver-input-report", "실행 전 입력 검사 결과").child(report);
                pane.child(self.review.report.track_section(group))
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
    div().child(table_with_spans("solver-input-checklist", "실행 전 입력 검사", &["검사 항목", "사용 상태", "입력값과 근거"], &[2, 2, 4], data))
}

/// @brief 실행 준비와 검증 범위 안내에 같은 입력 검사 결과를 사용한다.
fn checked_report(preview: Option<&MeshPreview>) -> Option<&Value>
{
    match preview
    {
        Some(MeshPreview::Ready { report, .. }) if report["model"].is_object() && report["desktop_scope"].is_object() => Some(report),
        _ => None,
    }
}

fn input_source(project: &SharedString, revision: Option<&str>, report: Option<&Value>, physical: Option<&FocusTarget>) -> Div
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
            .child(label("solver-input-runtime-profile", text(&runtime["runtime_profile"]).to_owned()));
        let message = "제작·실측 검증 미평가\n해석에 계측기 연결은 필요 없습니다.";
        if let Some(focus) = physical
        {
            let notice = review_group("solver-input-physical", message).track_focus(&focus.handle())
                .text_sm().text_color(rgb(0x425970)).child(message);
            // 개정과 실행 환경까지 함께 보여 주되 카드가 본문보다 길면 마지막 안내를 우선한다.
            return focus.track_group(card.child(notice), |parts| parts.last());
        }
        card = card.child(label("solver-input-physical", message.to_owned()));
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
            shown(&row["conductivity"]["value_si"], "S·m⁻¹"), sources])
    }).collect();
    div().child(table_with_spans("solver-input-materials", "실행 재료 출처", &["재료", "상대 유전율", "손실 탄젠트", "전도도", "출처"], &[3, 2, 2, 3, 3], data))
}

/// @brief 초점을 받은 제목과 표도 단추처럼 표시하되 초점 이동으로 표의 너비가 바뀌지 않게 한다.
fn review_group(id: &'static str, title: &'static str) -> gpui::Stateful<Div>
{
    div().id(id).accessibility_id(id).role(Role::Group).aria_label(title).min_w_0()
        .border_2().border_color(gpui::rgba(0)).rounded(px(3.))
        .focus(|style| style.border_color(rgb(0x125ca5)))
}

fn review_message(id: &'static str, role: Role, message: String) -> gpui::Stateful<Div>
{
    div().id(id).accessibility_id(id).role(role).aria_label(message.clone()).child(message)
        .when(role == Role::Alert, |bar| bar.p_2().rounded(px(3.)).bg(rgb(0xffefed)).text_color(rgb(0x91251e)))
}

impl Workspace
{
    /// @brief 저장 조건과 같은 검사 상태로 이동하고 실제 접수는 명시 동작에 맡긴다.
    pub(crate) fn open_solver_review(&mut self, window: &mut Window, cx: &mut Context<Self>)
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
