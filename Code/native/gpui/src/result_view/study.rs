//! @brief 봉인한 연구의 당시 판정과 실행을 열고 입력 개정과 결과 출처를 지킨다.

mod adaptive;
mod assessment;
mod historical;
mod list;
mod navigation;
mod peak;
mod progress;
mod properties;
mod radiation;
#[cfg(test)]
mod tests;

use super::{Tab, array, status, table, table_with_spans};
use crate::workspace::{FocusTarget, Workspace, section_title};
use gpui::{Context, Div, FocusHandle, Role, ScrollHandle, Stateful, Window, div, prelude::*, rgb};
use list::StudyList;
use serde_json::Value;
use tracewave_core::Project;
use uuid::Uuid;

/// @brief 저장한 격자 연구는 최대 여섯 수준, 전계 연구는 기준 뒤 최대 다섯 번 세분화한다.
const LEVELS: usize = 6;

/// @brief 프로젝트에 저장한 연구와 별도 보존본의 출처를 섞지 않는다.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Selection
{
    Native(Uuid),
    Historical,
}

/// @brief 실행 링크와 새로 여는 보고서의 판정을 같은 연구에 한정한다.
pub(super) struct StudyView
{
    entries: Value,
    selected: Option<Selection>,
    report: Value,
    error: Option<String>,
    run_error: Option<String>,
    linked: Option<(Uuid, Uuid)>,
    tab_focus: FocusHandle,
    list: StudyList,
    overview: FocusTarget,
    peak: peak::Peak,
    progress: FocusTarget,
    adaptive: adaptive::Adaptive,
    runs: [FocusTarget; LEVELS],
    radiation: radiation::Radiation,
    return_focus: FocusTarget,
    show_historical_sources: bool,
    historical_focus: FocusTarget,
}

impl StudyView
{
    /// @brief 목록의 스크롤과 각 보고서의 키보드 조작을 따로 관리한다.
    pub(super) fn new(_scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            entries: Value::Null,
            selected: None,
            report: Value::Null,
            error: None,
            run_error: None,
            linked: None,
            tab_focus: cx.focus_handle().tab_index(7).tab_stop(true),
            list: StudyList::new(window, cx),
            overview: FocusTarget::new(40, window, cx),
            peak: peak::Peak::new(window, cx),
            progress: FocusTarget::new(51, window, cx),
            adaptive: adaptive::Adaptive::new(window, cx),
            runs: std::array::from_fn(|index| FocusTarget::new(41 + index as isize, window, cx)),
            radiation: radiation::Radiation::new(window, cx),
            return_focus: FocusTarget::new(40, window, cx),
            show_historical_sources: false,
            historical_focus: FocusTarget::new(49, window, cx),
        }
    }

    /// @brief 원본 실행에서 복귀할 때 선택한 연구를 유지하고 탭 제목에 초점을 돌린다.
    pub(super) fn tab_focus(&self) -> &FocusHandle
    {
        &self.tab_focus
    }

    /// @brief 연관 원본을 조회하기 전에도 이전 연구의 판정과 이동 링크를 분리한다.
    fn select(&mut self, project: &Project, selection: Selection)
    {
        self.selected = Some(selection);
        self.linked = None;
        self.run_error = None;
        self.peak.clear();
        self.report = Value::Null;
        self.error = None;
        if let Selection::Native(id) = selection
        {
            match project.saved_study_report(id)
            {
                Ok(report) => self.report = report,
                Err(error) => self.error = Some(error.to_string()),
            }
        }
        self.adaptive.reload(project, &self.report, selection);
        self.radiation.reload(project, &self.report, selection);
    }

    /// @brief 선택·오류·보존 보고서의 각 상태에서 안내와 확인 위치를 함께 표시한다.
    pub(super) fn render_report(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().w_full().min_w_0().flex().flex_col().gap_2().text_sm().text_color(rgb(0x20344c));
        if self.selected.is_none()
        {
            return panel.child(status("study-select", "목록에서 격자 연구를 선택하십시오.".to_owned()));
        }
        let historical = self.selected == Some(Selection::Historical);
        let title = if historical
        {
            "RO4350B 도체 손실 정밀 연구"
        }
        else
        {
            self.report["name"].as_str().unwrap_or("격자 연구")
        };
        let intro = div().id("study-report-overview").accessibility_id("study-report-overview")
            .role(Role::Group).aria_label(format!("{title} · 읽기 전용 수렴 연구 보고서"))
            .flex().flex_col().gap_1().border_l_2().border_color(rgb(0xd5deea)).pl_2()
            .focus(|style| style.border_color(rgb(0x1464ce)).bg(rgb(0xf0f5fc)))
            .child(status("study-name", title.to_owned()).text_color(rgb(0x20344c)))
            .child(status("study-report-policy", "저장된 연구 조건과 당시 판정을 읽기 전용으로 표시합니다.".to_owned()));
        panel = panel.child(self.overview.track(intro));
        if historical
        {
            return panel.child(historical::render(self.show_historical_sources, &self.historical_focus, cx));
        }
        if let Some(error) = &self.error
        {
            return panel.child(problem("study-report-error", error));
        }
        let cases = array(&self.report["cases"]);
        panel.child(case_table(cases))
            .child(self.run_buttons(cx))
            .when(self.report["specification"]["field_adaptive"].is_object(),
                |panel| panel.child(self.adaptive_panel(cx)).child(self.progress_button(cx)))
            .when_some(self.run_error.as_ref(), |panel, error| panel.child(problem("study-open-problem", error)))
            .when(self.report["assessment"]["reference_radiation_budget"].is_object(),
                |panel| panel.child(self.radiation_panel(cx)))
            .child(assessment::render(self, cx))
    }
}

/// @brief 무결성 오류와 실행 열기 오류를 다른 영역에서 안내한다.
fn problem(id: &'static str, error: &str) -> Stateful<Div>
{
    div().id(id).accessibility_id(id).role(Role::Alert).aria_label(error.to_owned())
        .p_2().bg(rgb(0xffefed)).text_color(rgb(0x91251e)).child(error.to_owned())
}

/// @brief 사례의 실행 단계는 판정 상태와 독립적으로 기록한다.
fn case_table(cases: &[Value]) -> gpui::Stateful<Div>
{
    let rows = cases.iter().enumerate().map(|(index, case)|
    {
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

/// @brief 식별자가 없으면 해당 실행을 열지 않는다.
fn identity(value: &Value) -> Option<Uuid>
{
    Uuid::parse_str(value.as_str()?).ok()
}

/// @brief 미기록 수치는 영으로 채우지 않는다.
fn metric(value: &Value, unit: &str) -> String
{
    value.as_f64().map_or_else(|| "미기록".to_owned(), |number| format!("{number}{unit}"))
}

/// @brief 기록 주파수를 GHz 단위로 표시한다.
fn ghz(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "미기록".to_owned(), |number| format!("{} GHz", number / 1e9))
}

/// @brief 기준 수지와 잔차는 원래 분율을 백분율로 바꿔 표시한다.
fn percentage(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "미기록".to_owned(), |number| format!("{:.8} %", 100. * number))
}

/// @brief 격자 연구의 진행 상태를 수렴 판정과 따로 번역한다.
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

/// @brief 게시한 판정 문구만 옮기며 새 판정은 계산하지 않는다.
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
