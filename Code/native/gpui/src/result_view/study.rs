//! @brief 봉인한 격자 연구의 당시 판정과 후보 실행을 읽기 전용으로 연다.

mod historical;

use gpui::{
    ClickEvent, Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Stateful, Subscription,
    Window, div, prelude::*, px, rgb,
};
use serde_json::{Value, json};
use tracewave_core::Project;
use uuid::Uuid;

use super::{Scope, Tab, action, action_with_focus, array, source_button, status, table, table_with_spans};
use crate::workspace::{Workspace, control, scroll_focus_if, section_title};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selection
{
    Native(Uuid),
    Historical,
}

pub(super) struct StudyView
{
    entries: Value,
    selected: Option<Selection>,
    report: Value,
    error: Option<String>,
    linked: Option<Uuid>,
    tab_focus: FocusHandle,
    return_focus: FocusHandle,
    show_historical_sources: bool,
    historical_focus: FocusHandle,
    historical_anchor: ScrollAnchor,
    _historical_scroll: Subscription,
}

impl StudyView
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let historical_focus = cx.focus_handle().tab_index(49).tab_stop(true);
        let historical_anchor = ScrollAnchor::for_handle(scroll.clone());
        let historical_scroll = scroll_focus_if(&historical_focus, &historical_anchor, Window::last_input_was_keyboard, window, cx);
        Self {
            entries: Value::Null,
            selected: None,
            report: Value::Null,
            error: None,
            linked: None,
            tab_focus: cx.focus_handle().tab_index(7).tab_stop(true),
            return_focus: cx.focus_handle().tab_index(40).tab_stop(true),
            show_historical_sources: false,
            historical_focus,
            historical_anchor,
            _historical_scroll: historical_scroll,
        }
    }

    pub(super) fn tab_focus(&self) -> &FocusHandle
    {
        &self.tab_focus
    }

    /// @brief 같은 프로젝트의 연구 목록과 선택한 보고서의 원본을 확인한다.
    pub(super) fn list(&mut self, project: &Project)
    {
        self.entries = project.study_list();
        if let Some(Selection::Native(id)) = self.selected
        {
            self.select(project, id);
        }
    }

    fn select(&mut self, project: &Project, id: Uuid)
    {
        self.selected = Some(Selection::Native(id));
        self.report = Value::Null;
        self.error = None;
        match project.saved_study_report(id)
        {
            Ok(report) => self.report = report,
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    pub(super) fn render_list(&self, cx: &mut Context<Workspace>) -> Div
    {
        let rows = array(&self.entries["studies"]);
        div().w(px(326.)).flex_none().flex().flex_col().gap_2()
            .child(section_title("저장된 격자 연구"))
            .when(rows.is_empty(), |panel| {
                panel.child(status("study-empty", "이 프로젝트에 등록된 격자 연구가 없습니다.".to_owned()))
            })
            .children(rows.iter().enumerate().filter_map(|(index, row)| {
                let id = identity(&row["study_id"])?;
                let name = row["name"].as_str().unwrap_or("격자 연구");
                let state = study_state(&row["state"]);
                Some(source_button(format!("study-report-{index}"), format!("{name} · {state}"), index,
                    self.selected == Some(Selection::Native(id)))
                    .on_click(action(cx, move |view, project| view.study.select(project, id))))
            }))
            .child(section_title("보존 보고서"))
            .child(source_button("study-historical-ro4350b".to_owned(), "RO4350B 도체 손실 정밀 연구".to_owned(), rows.len(),
                self.selected == Some(Selection::Historical))
                .on_click(action(cx, |view, _| {
                    view.study.selected = Some(Selection::Historical);
                })))
    }

    pub(super) fn render_report(&self, cx: &mut Context<Workspace>) -> Div
    {
        if self.selected == Some(Selection::Historical)
        {
            return historical::render(self.show_historical_sources, &self.historical_focus, &self.historical_anchor, cx);
        }
        let report = &self.report;
        let panel = div().flex().flex_col().gap_3();
        if let Some(error) = &self.error
        {
            return panel.child(div().id("study-report-error").accessibility_id("study-report-error").role(Role::Alert)
                .aria_label(error.clone()).child(error.clone()));
        }
        if report.is_null()
        {
            return panel.child(status("study-select", "목록에서 격자 연구를 선택하십시오.".to_owned()));
        }
        let revision = report["snapshot"]["revision_id"].as_str().unwrap_or("미기록");
        let snapshot = report["snapshot"]["snapshot_id"].as_str().unwrap_or("미기록");
        let relation = if report["source_revision_matches_current"] == true { "현재 설계" } else { "과거 설계" };
        let cases = array(&report["cases"]);
        let evidence = report_evidence()
            .child(status("study-status", format!("{} · 읽기 전용", study_state(&report["state"]))))
            .child(status("study-revision", format!("입력 개정 {revision} · {relation}")))
            .child(status("study-snapshot", format!("입력 스냅샷 {snapshot}")))
            .when_some(report["assessment_artifact"]["sha256"].as_str(), |panel, digest| {
                panel.child(status("study-report-digest", format!("판정 파일 SHA-256 {digest}")))
            })
            .child(status("study-validation", "독립 물리 검증 미확립 · 제작 미검증 · 실측 미검증".to_owned()));
        let results = div().flex_1().min_w(px(365.)).flex().flex_col().gap_3()
            .child(case_table(cases))
            .child(div().flex().flex_wrap().gap_2().children(cases.iter().enumerate().filter_map(|(index, case)| {
                let id = identity(&case["result_id"])?;
                Some(source_button(format!("study-open-run-{index}"), format!("격자 수준 {} 원본 실행 열기", index + 1), 22 + index, false)
                    .on_click(cx.listener(move |workspace, event, window, cx| {
                        open_run(workspace, event, window, cx, id);
                    })))
            })));
        panel.child(status("study-name", report["name"].as_str().unwrap_or("격자 연구").to_owned()))
            .child(div().flex().flex_wrap().items_start().gap_3().child(results).child(evidence))
            .child(assessment(report))
    }

    pub(super) fn return_to_report(&self, source: &Value, cx: &mut Context<Workspace>) -> Option<gpui::Stateful<Div>>
    {
        self.linked.filter(|id| source["artifact_id"] == json!(id))?;
        Some(control("study-return-report", "수렴 연구 보고서로 돌아가기", 40).track_focus(&self.return_focus)
            .on_click(action_with_focus(cx, |view, project| {
                view.study.linked = None;
                view.tab = Tab::Studies;
                view.study.list(project);
                Some(view.study.tab_focus.clone())
            })))
    }
}

fn open_run(workspace: &mut Workspace, _: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>, id: Uuid)
{
    if let Some(focus) = workspace.update_results(|view, project| {
        view.study.linked = Some(id);
        view.tab = Tab::Network;
        view.open_scope(project, Scope::Solver);
        view.select(project, json!({"kind":"solver","artifact_id":id}));
        view.study.return_focus.clone()
    })
    {
        workspace.scroll.set_offset(Default::default());
        focus.focus(window, cx);
        cx.notify();
    }
}

fn case_table(cases: &[Value]) -> gpui::Stateful<Div>
{
    let rows = cases.iter().enumerate().map(|(index, case)| {
        let state = match case["phase"].as_str()
        {
            Some("done") => "완료",
            Some("solve") => "해석 단계",
            Some("prepare") => "준비 단계",
            _ => "미기록",
        };
        let points = case["native_grid_points"].as_u64().map_or_else(|| "미기록".to_owned(), |value| value.to_string());
        let attempts = case["attempt_count"].as_u64().map_or_else(|| "미기록".to_owned(), |value| value.to_string());
        (format!("study-case-{index}"), vec![(index + 1).to_string(), metric(&case["grid_mm"], " mm"),
            state.to_owned(), points, attempts])
    }).collect();
    table("study-cases", "봉인한 격자 연구 후보", &["수준", "설정 격자", "실행 상태", "실제 격자점", "접수 시도"], rows)
}

fn assessment(report: &Value) -> Div
{
    let saved = &report["assessment"];
    let panel = div().flex().flex_col().gap_2().child(section_title("저장 당시 판정"));
    if saved.is_null()
    {
        return panel.child(status("study-no-assessment", "게시된 당시 판정이 없습니다.".to_owned()));
    }
    let profile = &report["specification"];
    let minimum_levels = ["port_profile", "radiation_profile"].into_iter()
        .filter_map(|key| profile[key]["minimum_levels"].as_u64()).max();
    let completed = array(&report["cases"]).iter().filter(|case| case["phase"] == "done").count();
    let minimum = minimum_levels.map_or_else(|| "미기록".to_owned(), |value| value.to_string());
    let convergence = format!("포트 {} · 방사 {} · 전체 축 {}", verdict(&saved["port_stability"]),
        verdict(&saved["radiation_mesh_stability"]), verdict(&saved["all_axes_convergence"]));
    let loss = format!("총 에너지 수지 {} · 개별 손실 수렴 {}", verdict(&saved["reference_energy_closure"]),
        verdict(&saved["individual_loss_stability"]));
    panel.child(status("study-levels", format!("완료 수준 {completed}개 · 최소 요구 수준 {minimum}개")))
        .child(status("study-convergence", convergence))
        .child(comparison_table(&saved["comparisons"]))
        .child(status("study-loss", loss))
        .when(saved["reference_radiation_budget"].is_object(), |panel| {
            panel.child(budget_table(&saved["reference_radiation_budget"]))
        })
}

fn report_evidence() -> Stateful<Div>
{
    div().id("study-report-evidence").accessibility_id("study-report-evidence").role(Role::Group)
        .aria_label("수렴 연구 보고서 근거").w(px(234.)).max_w_full().flex_none().flex().flex_col().gap_2().p_2()
        .bg(rgb(0xf8fafc)).border_1().rounded(px(4.)).border_color(rgb(0xd0d8e3))
        .child(section_title("보고서 근거"))
}

fn comparison_table(pairs: &Value) -> gpui::Stateful<Div>
{
    let rows = array(pairs).iter().enumerate().map(|(index, pair)| {
        let left = pair["left"].as_u64().unwrap_or(index as u64) + 1;
        let right = pair["right"].as_u64().unwrap_or(index as u64 + 1) + 1;
        let port = &pair["port"];
        let maximum = metric(&port["metrics"]["max_s11_complex_delta"], "");
        let limit = metric(&port["acceptance_profile"]["max_s11_complex_delta"], "");
        let frequency = ghz(&port["metrics"]["worst_s11_frequency_hz"]);
        let status = format!("포트 {} · 방사 {}", verdict(&port["status"]), verdict(&pair["radiation"]["status"]));
        (format!("study-pair-{index}"), vec![format!("{left}–{right}"), maximum, limit, frequency, status])
    }).collect();
    table_with_spans("study-pairs", "인접 격자 쌍의 저장 당시 판정", &["수준", "최대 복소 S11 차이", "허용값", "최대 차이 주파수", "저장 판정"],
        &[1,3,2,3,3], rows)
}

fn budget_table(budget: &Value) -> gpui::Stateful<Div>
{
    let rows = array(&budget["frequencies"]).iter().enumerate().map(|(index, row)| {
        let direct = percentage(&row["port_wave_relative_residual"]);
        let reason = if row["reason"] == "missing_exact_port_sample" { "미확립 · 같은 주파수의 포트 표본 없음" }
            else { verdict(&row["status"]) };
        let power = row["sphere_power_w_s2"].as_f64().map_or_else(|| "미기록".to_owned(), |value| format!("{value:.9e} W·s²"));
        (format!("study-budget-{index}"), vec![ghz(&row["frequency_hz"]), power, percentage(&row["sphere_relative_error"]),
            direct, reason.to_owned()])
    }).collect();
    table_with_spans("study-budget", "기준 후보의 구면 적분과 직접 포트 수지",
        &["주파수", "구면 전력", "구면 상대 오차", "직접 포트 잔차", "당시 수치 판정"], &[2,3,2,2,4], rows)
}

fn identity(value: &Value) -> Option<Uuid>
{
    Uuid::parse_str(value.as_str()?).ok()
}

fn metric(value: &Value, unit: &str) -> String
{
    value.as_f64().map_or_else(|| "미기록".to_owned(), |number| format!("{number}{unit}"))
}

fn ghz(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "미기록".to_owned(), |number| format!("{} GHz", number / 1e9))
}

fn percentage(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "미기록".to_owned(), |number| format!("{:.8} %", 100. * number))
}

fn study_state(value: &Value) -> &str
{
    match value.as_str()
    {
        Some("ready") => "준비됨",
        Some("running") => "진행 중",
        Some("resuming") => "재개 중",
        Some("cancel_requested") => "취소 요청",
        Some("cancelled") => "취소됨",
        Some("interrupted") => "중단됨",
        Some("failed") => "실패",
        Some("blocked") => "차단됨",
        Some("completed") => "완료",
        _ => "미기록",
    }
}

fn verdict(value: &Value) -> &str
{
    match value.as_str()
    {
        Some("passed") => "통과",
        Some("established") => "확립",
        Some("failed") => "실패",
        Some("not_established") => "미확립",
        Some("within_initial_numerical_budget") => "초기 수치 허용 범위 이내",
        Some("outside_initial_numerical_budget") => "초기 수치 허용 범위 초과",
        Some("not_evaluated") | None => "미평가",
        Some(state) => state,
    }
}
