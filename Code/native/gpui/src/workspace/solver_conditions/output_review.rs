//! @brief 저장한 기록 요청과 준비 단계의 추정 범위, 실제 작업의 원본 확인을 분리한다.

mod evidence;
mod layout;
#[cfg(test)]
mod tests;

use super::{FocusTarget, MeshPreview, Section, Workspace, control, label, rows, section_title, shown,
    table_with_spans, text, uuid};
use gpui::{AccessibleAction, Context, Div, FontWeight, Role, ScrollHandle, Window, div, prelude::*, px, rgb};
use serde_json::Value;

pub(super) use layout::{condition_output, properties, supported};

/// @brief 준비 검토와 실제 작업 확인의 탭 순서를 유지한다.
pub(super) struct ReviewFocus
{
    action: FocusTarget,
    result: FocusTarget,
    pub(super) history: evidence::History,
}

impl ReviewFocus
{
    /// @brief 키보드 초점이 있는 단추와 검토 제목만 작업 영역 안으로 이동한다.
    pub(super) fn new(_scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            action: FocusTarget::new(47, window, cx),
            result: FocusTarget::new(48, window, cx),
            history: evidence::History::new(window, cx),
        }
    }

    /// @brief 상태 전환과 관계없이 같은 접근성 실행 경로에서 검토를 요청한다.
    fn button(&self, id: &'static str, cx: &mut Context<Workspace>) -> Div
    {
        let invoke = cx.listener(|view, _: &(), _, cx| view.start_solver_mesh_preview(cx));
        let action = control(id, "기록 조건 상세 검토", 47)
            .on_click(cx.listener(|view, _, _, cx| view.start_solver_mesh_preview(cx)))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| invoke(&(), window, cx));
        // 초점이 검토 단추에 남아도 아래에 열린 시간·원시 출력 추정값부터 볼 수 있게 한다.
        div().flex().child(self.action.track_section(action))
    }

    /// @brief 긴 자원 표 전체가 초점 영역을 덮지 않도록 표 직전의 제목에 초점을 둔다.
    fn result(&self, detail: Div) -> Div
    {
        let title = div().id("solver-output-review-result").accessibility_id("solver-output-review-result")
            .role(Role::Group).aria_label("기록 조건 검토 결과")
            .text_sm().py_1().px_2().border_1().border_color(rgb(0xd5deea)).bg(rgb(0xf4f7fb))
            .focus(|style| style.border_color(rgb(0x1464ce)))
            .child("저장 조건의 계산 범위와 자원 추정");
        div().flex().flex_col().gap_1().child(self.result.track_section(title)).child(detail)
    }
}

/// @brief 포트 복소 응답과 선택 기록의 요청 상태를 한곳에 표시한다.
pub(super) fn overview(settings: &Value) -> Div
{
    let selected = |key: &str| if settings[key].is_object() { "요청" } else { "미기록" };
    let data = [
        ("port", "포트 복소 응답", "기본 기록"),
        ("radiation", "NF2FF 방사 자료", selected("radiation")),
        ("field", "전기장·자기장 자료", selected("field_probe")),
        ("loss", "유전체·도체 독립 손실", selected("power_balance")),
    ].into_iter().map(|(id, title, state)| (format!("solver-output-record-{id}"), vec![title.to_owned(), state.to_owned()])).collect();
    div().child(table_with_spans("solver-output-records", "기록할 자료", &["기록", "저장 조건"], &[3, 2], data))
}

/// @brief 자원 표와 메시 속성에서 같은 처리율 범위와 표시 정밀도를 쓴다.
pub(super) fn time_range(estimate: &Value) -> String
{
    match (estimate["wall_seconds_low"].as_f64(), estimate["wall_seconds_high"].as_f64())
    {
        (Some(low), Some(high)) => format!("{low:.2}–{high:.2} 초"),
        _ => "미정".to_owned(),
    }
}

/// @brief 추정 범위 전체가 계획 상한을 넘는 경우와 일부만 넘는 경우를 구분한다.
fn time_notice(estimate: &Value) -> Option<(&'static str, &'static str)>
{
    let high = estimate["wall_seconds_high"].as_f64()?;
    let limit = estimate["plan_wall_limit_seconds"].as_f64()?;
    if high <= limit
    {
        return None;
    }
    if estimate["wall_seconds_low"].as_f64().is_some_and(|low| low > limit)
    {
        return Some(("예상 하한도 초과", "가장 짧은 예상 계산 시간도 계획의 최대 한도를 넘습니다."));
    }
    Some(("초과 가능", "높은 쪽 시간 추정치가 계획의 최대 한도를 넘습니다."))
}

/// @brief 격자 속성의 한 줄 요약도 실행 전 검토와 같은 기준을 적용한다.
pub(super) fn time_overrun(estimate: &Value) -> Option<&'static str>
{
    time_notice(estimate).map(|(summary, _)| summary)
}

/// @brief 계획의 참고 처리율, 예상 저장량과 명시한 실행 한도를 실제 계산 기록과 구분해 표시한다.
pub(super) fn budget(report: &Value) -> Div
{
    let estimate = &report["execution_estimate"];
    let data = [
        ("time", "기준 처리율의 계산 시간", time_range(estimate)),
        ("memory", "예상 메모리", shown(&estimate["memory_bytes"], "바이트")),
        ("raw", "예상 원시 출력", shown(&estimate["raw_output_bytes"], "바이트")),
        ("steps", "최대 계산 단계", shown(&estimate["max_timesteps"], "단계")),
        ("threads", "계산 스레드", shown(&estimate["num_threads"], "개")),
        ("time-limit", "실행 시간 한도 최댓값", shown(&estimate["plan_wall_limit_seconds"], "초")),
        ("excitation-limit", "급전 하나의 계산 시간 한도", shown(&estimate["excitation_wall_limit_seconds"], "초")),
        ("file-limit", "개별 원문 최대 크기", shown(&report["estimated"]["max_artifact_bytes"], "바이트")),
        ("package-limit", "묶음 용량 한도", shown(&estimate["package_limit_bytes"], "바이트")),
    ].into_iter().map(|(id, title, value)| (format!("solver-output-budget-{id}"), vec![title.to_owned(), value])).collect();
    div().flex().flex_col().gap_2()
        .child(table_with_spans("solver-output-budget", "준비 단계의 시간·자원 추정", &["항목", "추정치 또는 한도"], &[3, 2], data))
        .children(time_warning(report, "solver-output-budget-time-review"))
}

/// @brief 입력 검사와 자원 표에는 같은 추정치 경고를 표시하고 실행 차단 판정은 코어에 맡긴다.
pub(super) fn time_warning(report: &Value, id: &'static str) -> Option<gpui::Stateful<Div>>
{
    let (_, message) = time_notice(&report["execution_estimate"])?;
    Some(label(id, message.to_owned())
        .px_2().py_1().rounded(px(3.)).border_1().border_color(rgb(0xf1cb86))
        .bg(rgb(0xfff8e8)).text_color(rgb(0x804800)))
}
