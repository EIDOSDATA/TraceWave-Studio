//! @brief 저장한 기록 선택과 같은 네이티브 준비의 자원 추정치를 표시한다.

use super::{Workspace, control, label, shown, table_with_spans};
use crate::workspace::scroll_focus;
use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*, px, rgb};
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
pub(super) fn time_overrun(estimate: &Value) -> Option<&'static str>
{
    let high = estimate["wall_seconds_high"].as_f64()?;
    let limit = estimate["plan_wall_limit_seconds"].as_f64()?;
    if high <= limit
    {
        return None;
    }
    if estimate["wall_seconds_low"].as_f64().is_some_and(|low| low > limit)
    {
        return Some("예상 하한도 초과");
    }
    Some("초과 가능")
}

/// @brief 계획의 참고 처리율, 예상 저장량과 명시한 실행 한도를 실제 계측값과 구분해 표시한다.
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
    time_overrun(&report["execution_estimate"])?;
    Some(label(id, "높은 쪽 시간 추정치가 계획의 최대 한도를 넘습니다.".to_owned())
        .px_2().py_1().rounded(px(3.)).border_1().border_color(rgb(0xf1cb86))
        .bg(rgb(0xfff8e8)).text_color(rgb(0x804800)))
}

#[cfg(test)]
mod tests
{
    use super::{time_overrun, time_range, time_warning};
    use serde_json::json;

    /// @brief 급전 수가 다른 두 추정과 경곗값을 대조하고 누락값을 0초로 표시하지 않는다.
    #[test]
    fn mesh_range_and_plan_limit_share_the_same_estimate()
    {
        let mut cost = json!({"wall_seconds_low":132.82, "wall_seconds_high":398.46, "plan_wall_limit_seconds":240});
        assert_eq!(time_range(&cost), "132.82–398.46 초");
        assert_eq!(time_overrun(&cost), Some("초과 가능"));
        cost["wall_seconds_low"] = json!(240);
        assert_eq!(time_overrun(&cost), Some("초과 가능"));
        cost["wall_seconds_low"] = json!(294.78);
        cost["wall_seconds_high"] = json!(884.33);
        assert_eq!(time_overrun(&cost), Some("예상 하한도 초과"));
        cost["wall_seconds_low"] = json!(null);
        assert_eq!(time_range(&cost), "미정");
        assert_eq!(time_overrun(&cost), Some("초과 가능"));
    }

    /// @brief 급전별 제한과 전체 실행 한도를 구분하고 경곗값이나 미정값에서 초과로 단정하지 않는다.
    #[test]
    fn time_warning_needs_both_plan_limit_and_higher_upper_estimate()
    {
        let mut report = json!({"execution_estimate":{
            "wall_seconds_high":240, "excitation_wall_limit_seconds":120
        }});
        let id = "solver-input-time-review";
        assert!(time_warning(&report, id).is_none());
        report["execution_estimate"]["plan_wall_limit_seconds"] = json!(240);
        assert!(time_warning(&report, id).is_none());
        report["execution_estimate"]["wall_seconds_high"] = json!(398.46);
        assert!(time_warning(&report, id).is_some());
        report["execution_estimate"]["wall_seconds_high"] = json!(null);
        assert!(time_warning(&report, id).is_none());
    }
}
