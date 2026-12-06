//! @brief 저장한 기록 선택과 같은 네이티브 준비의 자원 추정치를 표시한다.

use super::{Workspace, control, label, shown, table_with_spans};
use crate::workspace::scroll_focus;
use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*};
use serde_json::Value;

pub(super) struct ReviewFocus
{
    action_anchor: ScrollAnchor,
    action_focus: FocusHandle,
    result_anchor: ScrollAnchor,
    result_focus: FocusHandle,
    _scroll: [Subscription; 2],
}

impl ReviewFocus
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let action_anchor = ScrollAnchor::for_handle(scroll.clone());
        let action_focus = cx.focus_handle().tab_index(47).tab_stop(true);
        let result_anchor = ScrollAnchor::for_handle(scroll.clone());
        let result_focus = cx.focus_handle().tab_index(48).tab_stop(true);
        let reveal = [
            scroll_focus(&action_focus, &action_anchor, window, cx),
            scroll_focus(&result_focus, &result_anchor, window, cx),
        ];
        Self { action_anchor, action_focus, result_anchor, result_focus, _scroll: reveal }
    }

    /// @brief 키보드로 검토 진입점에 닿으면 같은 저장 내용의 버튼을 화면에 올린다.
    pub(super) fn button(&self, id: &'static str, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        div().id("solver-output-review-action").anchor_scroll(Some(self.action_anchor.clone())).flex()
            .child(control(id, "기록 조건 상세 검토", 47).track_focus(&self.action_focus)
                .on_click(cx.listener(|view, _, _, cx| view.start_solver_mesh_preview(cx))))
    }

    /// @brief 검토 뒤 Tab으로 추정표나 차단 진단의 시작으로 이동한다.
    pub(super) fn result(&self, detail: Div) -> gpui::Stateful<Div>
    {
        div().id("solver-output-review-result").accessibility_id("solver-output-review-result")
            .anchor_scroll(Some(self.result_anchor.clone())).track_focus(&self.result_focus)
            .role(Role::Group).aria_label("기록 조건 검토 결과").child(detail)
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

/// @brief 계획의 참고 처리율, 예상 저장량과 명시한 실행 한도를 실제 계측값과 구분해 표시한다.
pub(super) fn budget(report: &Value) -> Div
{
    let estimate = &report["execution_estimate"];
    let estimated_time = match (estimate["wall_seconds_low"].as_f64(), estimate["wall_seconds_high"].as_f64())
    {
        (Some(low), Some(high)) => format!("{low:.2}–{high:.2} 초"),
        _ => "미정".to_owned(),
    };
    let data = [
        ("time", "기준 처리율의 계산 시간", estimated_time),
        ("memory", "예상 메모리", shown(&estimate["memory_bytes"], "바이트")),
        ("raw", "예상 원시 출력", shown(&estimate["raw_output_bytes"], "바이트")),
        ("steps", "최대 계산 단계", shown(&estimate["max_timesteps"], "단계")),
        ("threads", "계산 스레드", shown(&estimate["num_threads"], "개")),
        ("time-limit", "실행 시간 한도 최댓값", shown(&estimate["plan_wall_limit_seconds"], "초")),
        ("excitation-limit", "급전 하나의 계산 시간 한도", shown(&estimate["excitation_wall_limit_seconds"], "초")),
        ("file-limit", "개별 원문 최대 크기", shown(&report["estimated"]["max_artifact_bytes"], "바이트")),
        ("package-limit", "묶음 용량 한도", shown(&estimate["package_limit_bytes"], "바이트")),
    ].into_iter().map(|(id, title, value)| (format!("solver-output-budget-{id}"), vec![title.to_owned(), value])).collect();
    let above_limit = estimate["wall_seconds_high"].as_f64().zip(estimate["plan_wall_limit_seconds"].as_f64())
        .is_some_and(|(high, limit)| high > limit);
    div().flex().flex_col().gap_2()
        .child(table_with_spans("solver-output-budget", "준비 단계의 시간·자원 추정", &["항목", "추정치 또는 한도"], &[3, 2], data))
        .when(above_limit, |pane| pane.child(label("solver-output-budget-time-review",
            "높은 쪽 시간 추정치가 계획의 최대 한도를 넘습니다.".to_owned())))
}
