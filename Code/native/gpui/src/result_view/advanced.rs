//! @brief 고정된 원본의 기록 범위와 고급 분석별 지원 단계 및 필요 자료를 표시한다.

mod conditions;
mod evidence;
mod navigation;
mod support;
#[cfg(test)]
mod tests;

use crate::result_view::status;
use crate::workspace::{FocusTarget, Workspace};
use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Window, div, prelude::*, rgb};
use navigation::ReturnSource;
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;
use support::ANALYSES;
use tracewave_core::Project;

/// @brief 개별 분석의 설명과 현재 원본에서 검증한 포트 조건을 분리해 보관한다.
pub(super) struct AdvancedView
{
    generation: uuid::Uuid,
    selected: Option<usize>,
    scope_focus: [FocusTarget; ANALYSES.len()],
    row_scroll: [ScrollAnchor; ANALYSES.len()],
    reveal: Rc<Cell<Option<usize>>>,
    viewport: ScrollHandle,
    transfer: crate::scroll_target::Target,
    report: Option<Value>,
    error: Option<String>,
    back: Option<ReturnSource>,
}

impl AdvancedView
{
    /// @brief 다섯 설명과 원본 이동 명령의 초점을 실제 작업 영역에 연결한다.
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            generation: uuid::Uuid::new_v4(),
            selected: None,
            scope_focus: std::array::from_fn(|index| FocusTarget::new(42 + index as isize, window, cx)),
            row_scroll: std::array::from_fn(|_| ScrollAnchor::for_handle(scroll.clone())),
            reveal: Rc::new(Cell::new(None)),
            viewport: scroll.clone(),
            transfer: crate::scroll_target::Target::new(cx.focus_handle().tab_index(47).tab_stop(true), window, cx),
            report: None,
            error: None,
            back: None,
        }
    }

    /// @brief 선택 범위나 원본이 바뀌면 이전 조건과 복귀 경로를 해제한다.
    pub(super) fn reset(&mut self)
    {
        self.generation = uuid::Uuid::new_v4();
        self.report = None;
        self.error = None;
        self.back = None;
        self.reveal.set(None);
    }

    /// @brief 같은 결과를 다시 여는 경우에도 현재 편집 개정을 확인하고 오래된 조건은 표시하지 않는다.
    pub(super) fn read(&mut self, project: &Project, detail: &Value)
    {
        self.generation = uuid::Uuid::new_v4();
        self.report = None;
        self.error = None;
        if detail.is_null()
        {
            self.back = None;
            return;
        }
        match conditions::read(project, detail)
        {
            Ok(report) =>
            {
                self.report = Some(report);
            }
            Err(error) =>
            {
                self.back = None;
                self.error = Some(error);
            }
        }
    }

    /// @brief 다른 결과에서 복귀하면 펼친 설명 또는 첫 분석 단추로 이동한다.
    pub(super) fn entry_handle(&self) -> FocusHandle
    {
        self.scope_focus[self.selected.unwrap_or(0)].handle()
    }

    /// @brief 출처와 봉인 정보가 여전히 선택 원본과 같을 때만 조건을 제공한다.
    fn current(&self, detail: &Value) -> Option<&Value>
    {
        self.report.as_ref().filter(|report| conditions::matches_detail(detail, report))
    }

    /// @brief 지원 단계 표에는 실행 명령을 두지 않고 원본에 근거가 있는 이동만 허용한다.
    pub(super) fn render(&self, detail: &Value, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let current = self.current(detail);
        // 같은 실행을 가리키는 등록 자료라도 각 조회의 복귀 대상과 설명 단추는 구분한다.
        let support = div().min_w_0().w_full().flex().flex_col().gap_2()
            .child(status("advanced-r1", "R1에서 지원하는 평면 PCB 해석에는 계측기나 아래 고급 분석 자료가 필요 없습니다.".to_owned())
                .p_2().bg(rgb(0xeaf3ff)).text_color(rgb(0x1157b3)))
            .child(self.support_table(current.filter(|_| self.error.is_none()), cx));
        // 첫 설명으로 진입하면 표 머리글 위의 기본 해석 범위도 함께 보여 준다.
        let body = div().id(format!("advanced-view-{}", self.generation))
            .min_w_0().w_full().flex().flex_col().gap_2().text_sm().text_color(rgb(0x20344c))
            .child(if self.selected.is_none()
            {
                self.scope_focus[0].track_input_section(support)
            }
            else
            {
                support
            });
        let mut transfer = div().min_w_0().flex().flex_col().gap_2();
        if let Some(report) = current
        {
            transfer = transfer.child(conditions::port_conditions(report, &detail["descriptor"]))
                .children(self.navigation(report, cx));
        }
        let mismatch = self.report.is_some() && current.is_none();
        let error = self.error.as_deref().or_else(|| mismatch.then_some("선택한 결과와 고급 분석의 원본이 다릅니다. 결과를 다시 선택하십시오."));
        let transfer = transfer.when_some(error.map(str::to_owned), |body, message|
        {
            body.child(div().id("advanced-source-error").accessibility_id("advanced-source-error")
                .role(Role::Alert).aria_label(message.clone()).p_2().bg(rgb(0xffefed)).text_color(rgb(0x91251e)).child(message))
        });
        body.child(self.transfer.track_from_end(&self.viewport, transfer))
    }

    /// @brief 오른쪽 속성에 현재 원본의 당시 입력과 조회 조건을 표시한다.
    pub(super) fn properties(&self, detail: &Value) -> Div
    {
        div().min_w_0().child(conditions::properties(detail, self.current(detail)))
    }
}

/// @brief 원본의 검증 단계가 미확립인지 미평가인지 구분한다.
pub(super) fn validation_state(value: &Value) -> &str
{
    match value.as_str()
    {
        Some("not_established") => "미확립",
        Some("not_assessed") => "미평가",
        Some("not_recorded") => "미기록",
        Some("unknown") | None => "미정",
        Some(state) => state,
    }
}
