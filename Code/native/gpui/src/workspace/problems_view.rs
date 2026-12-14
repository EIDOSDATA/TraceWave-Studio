//! @brief 검사 시점의 입력과 현재 도면을 구별하고 유효한 기판 위치만 연다.

use gpui::{AccessibleAction, ClickEvent, Context, Div, KeyboardButton, Role, Stateful, Window,
    div, prelude::*, relative, rgb};
use std::rc::Rc;
use serde_json::Value;
use tracewave_core::{DesktopRuleInput, Project};
use uuid::Uuid;

use super::{FocusTarget, Pane, Workspace, control, geometry_properties::has_geometry_input, job_view::JobDock, label,
    named_control, named_control_frame, section_title};
use crate::board_scene::{Coordinate, Drawing, LayerVisibility};

mod diagnostics;
mod inspection;
mod layout;
mod navigation;
#[cfg(test)]
mod tests;
pub(super) mod rule_editor;
use diagnostics::*;
use inspection::Inspection;
use rule_editor::RuleEditor;

const PURPOSES: [(&str, &str, &str); 3] = [
    ("geometry", "problems-geometry", "형상"),
    ("step", "problems-step", "STEP"),
    ("em", "problems-em", "해석"),
];
const PAGE_SIZE: usize = 8;

#[derive(Clone)]
struct GeometryInput
{
    geometry: Uuid,
    field: String,
}

#[derive(Clone)]
enum ProblemInput
{
    Geometry(GeometryInput),
    Rule(DesktopRuleInput),
}

/// @brief 검사 결과와 행 선택을 보관하고 같은 페이지의 초점 대상을 재사용한다.
pub(super) struct ProblemView
{
    purpose: usize,
    inspection: Inspection,
    rule_editor: Option<RuleEditor>,
    selected: Option<usize>,
    offset: usize,
    check_focus: FocusTarget,
    purpose_focus: [FocusTarget; 3],
    row_focus: [FocusTarget; PAGE_SIZE],
    page_focus: [FocusTarget; 2],
    input_focus: FocusTarget,
    target_focus: Vec<FocusTarget>,
}

impl ProblemView
{
    /// @brief 검사, 목적, 행, 쪽, 선택한 문제의 동작 순으로 키보드 초점을 만든다.
    fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            purpose: 0,
            inspection: Inspection::new(),
            rule_editor: None,
            selected: None,
            offset: 0,
            check_focus: FocusTarget::new(28, window, cx),
            purpose_focus: std::array::from_fn(|i| FocusTarget::new(29 + i as isize, window, cx)),
            row_focus: std::array::from_fn(|i| FocusTarget::new(32 + i as isize, window, cx)),
            page_focus: std::array::from_fn(|i| FocusTarget::new(40 + i as isize, window, cx)),
            input_focus: FocusTarget::new(42, window, cx),
            target_focus: Vec::new(),
        }
    }

    /// @brief 코어가 반환한 원래 진단 순서를 유지한다.
    fn rows(&self) -> &[Value]
    {
        self.inspection.report.as_ref().and_then(|report| report["diagnostics"].as_array()).map_or(&[], Vec::as_slice)
    }

    /// @brief 검사 목적을 바꿀 때 다른 목적의 진단을 재사용하지 않는다.
    fn set_purpose(&mut self, purpose: usize)
    {
        if self.purpose != purpose
        {
            self.purpose = purpose;
            self.inspection = Inspection::new();
            self.selected = None;
            self.offset = 0;
            self.target_focus.clear();
        }
    }

    /// @brief 하단 문제 영역에서 해당 검사의 개정과 실제 진단을 간단히 보여준다.
    pub(super) fn render_preview(&self, project: &Project) -> Div
    {
        if let Some(warning) = self.inspection.warning()
        {
            let status = format!("{} · {warning} · 입력을 확인한 뒤 다시 검사하십시오.", PURPOSES[self.purpose].2);
            return div().child(label("problem-preview-status", status).text_color(rgb(0x84450a)));
        }
        let Some(revision) = self.inspection.revision() else
        {
            return div().child(label("job-dock-problem-empty", "검사한 입력이 없습니다.".to_owned()));
        };
        let rows = self.rows();
        let status = if revision == project.head()
        {
            let counts = self.inspection.report.as_ref().map(problem_counts).unwrap_or_default();
            format!("{} 검사 · {counts}", PURPOSES[self.purpose].2)
        }
        else
        {
            format!("이전 검사 · {} · 개정 {revision}", PURPOSES[self.purpose].2)
        };
        div().flex().flex_col().gap_1().child(label("problem-preview-status", status))
            .children(rows.iter().take(2).enumerate().map(|(index, row)|
                label(format!("problem-preview-{index}"), diagnostic_title(row)).truncate()))
    }
}

impl Workspace
{
    /// @brief 하단 문제 탭에서 기존 검사 기록과 검사 버튼을 연다.
    pub(super) fn open_problems(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.cancel_board_drag(cx);
        self.pane = Pane::Problems;
        self.select_job_dock(JobDock::Problems);
        let view = self.problems.get_or_insert_with(|| ProblemView::new(window, cx));
        if let Some(editor) = &view.rule_editor
        {
            editor.focus(window, cx);
        }
        else
        {
            view.inspection.renew_page();
            view.check_focus.focus(window, cx);
        }
        self.error = None;
        self.scroll.set_offset(Default::default());
        cx.notify();
    }

    /// @brief 현재 개정의 목적별 입력 검사를 실행하고 조회 화면을 갱신한다.
    fn check_problems(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.pane != Pane::Problems || self.has_input_review()
        {
            return;
        }
        if let Some(view) = self.problems.as_mut().filter(|view| view.rule_editor.is_none())
        {
            let result = self.project.desktop_design_problems(PURPOSES[view.purpose].0).and_then(|report|
            {
                let document = self.project.read_revision(self.project.head())?;
                let inputs = report["diagnostics"].as_array().into_iter().flatten()
                    .map(|row| problem_input(row, &document)).collect();
                Ok((report, inputs))
            });
            match result
            {
                Ok((report, inputs)) =>
                {
                    view.inspection.complete(report, inputs);
                    view.target_focus.clear();
                    view.offset = 0;
                    view.selected = None;
                }
                Err(error) => view.inspection.fail(error.to_string()),
            }
            self.error = None;
            view.check_focus.focus(window, cx);
            self.scroll.set_offset(Default::default());
            cx.notify();
        }
    }

    /// @brief 입력과 위치는 현재 표시 중인 문제표의 마지막 성공한 검사에서만 연다.
    fn active_inspection(&self, revision: Uuid) -> Option<&ProblemView>
    {
        if self.pane != Pane::Problems || self.has_input_review()
        {
            return None;
        }
        self.problems.as_ref().filter(|view| view.rule_editor.is_none() && view.inspection.current(revision))
    }

    /// @brief 검사 경로에 대응하는 도체 속성 또는 제한 수량을 연다.
    fn open_problem_input(&mut self, revision: Uuid, input: &ProblemInput, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.active_inspection(revision).is_none()
        {
            return;
        }
        if self.project.head() != revision
        {
            self.error = Some("현재 편집 개정으로 다시 검사하십시오.".to_owned());
            cx.notify();
            return;
        }
        match input
        {
            ProblemInput::Geometry(input) => self.open_geometry_input_from_problem(
                revision, input.geometry, &input.field, window, cx),
            ProblemInput::Rule(input) => self.open_rule_input_from_problem(revision, *input, window, cx),
        }
    }

    /// @brief 선택된 진단의 표시 중인 도체와 코어가 기록한 검사점만 기판에 표시한다.
    fn locate_problem(&mut self, revision: Uuid, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = self.active_inspection(revision) else
        {
            return;
        };
        let Some(row) = view.selected.and_then(|index| view.rows().get(index)) else
        {
            return;
        };
        if self.project.head() != revision || !view.visible_targets(row, &self.drawing, &self.visibility)
            .any(|(target, _)| target == id)
        {
            self.error = Some("현재 표시와 개정으로 다시 검사하십시오.".to_owned());
            cx.notify();
            return;
        }
        let point = location(row);
        self.locate_board_entity(id, window, cx);
        if self.pane == Pane::Design && self.error.is_none() && self.project.saved_revision() == revision
        {
            self.board_edit.mark_checked_location(revision, id, point);
        }
    }

    /// @brief 검사 개정과 표시 중인 레이어를 확인하고 2D 설계에서 도체를 선택한다.
    pub(super) fn locate_checked_conductor(&mut self, revision: Uuid, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
        -> Option<String>
    {
        if self.project.head() != revision
        {
            return Some("현재 저장 개정을 검사한 뒤 도체 위치를 여십시오.".to_owned());
        }
        if !self.drawing.shows_entity(id, &self.visibility)
        {
            return Some("설계 화면에서 해당 도체의 레이어를 표시하십시오.".to_owned());
        }
        self.locate_board_entity(id, window, cx);
        self.error.take()
    }

    /// @brief 현재 편집 초안을 보존하면서 2D 설계에 같은 형상 객체를 표시한다.
    pub(super) fn locate_board_entity(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.design_is_editing()
        {
            self.error = Some("설계 화면에서 열어 둔 편집을 마친 뒤 위치를 여십시오.".to_owned());
            cx.notify();
            return;
        }
        self.cancel_board_drag(cx);
        self.board_edit.clear_checked_location();
        self.selected = Some(id);
        self.pane = Pane::Design;
        self.error = None;
        self.scroll_to_design(cx);
        if let Some(focus) = self.board_edit.focus.as_ref().or(self.design_tab_focus.as_ref())
        {
            focus.focus(window, cx);
        }
        cx.notify();
    }
}
