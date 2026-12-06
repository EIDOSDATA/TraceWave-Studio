//! @brief 현재 개정의 설계 입력 진단을 조회하고 실제 기판 객체로 이동한다.

use gpui::{ClickEvent, Context, Div, FocusHandle, KeyboardButton, Role, Window, div, prelude::*, relative, rgb};
use serde_json::Value;
use tracewave_core::Project;
use uuid::Uuid;

use super::{Pane, Workspace, control, job_view::JobDock, label, named_control, section_title};
use crate::board_scene::{Drawing, LayerVisibility};

const PURPOSES: [(&str, &str, &str); 3] = [
    ("geometry", "problems-geometry", "형상"),
    ("step", "problems-step", "STEP"),
    ("em", "problems-em", "해석"),
];
const PAGE_SIZE: usize = 8;

pub(super) struct ProblemView
{
    purpose: usize,
    report: Option<Value>,
    selected: Option<usize>,
    offset: usize,
    check_focus: FocusHandle,
}

impl ProblemView
{
    fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self { purpose: 0, report: None, selected: None, offset: 0,
            check_focus: cx.focus_handle().tab_index(24).tab_stop(true) }
    }

    fn rows(&self) -> &[Value]
    {
        self.report.as_ref().and_then(|report| report["diagnostics"].as_array()).map_or(&[], Vec::as_slice)
    }

    fn revision(&self) -> Option<Uuid>
    {
        self.report.as_ref().and_then(|report| report["revision_id"].as_str()).and_then(|id| Uuid::parse_str(id).ok())
    }

    /// @brief 하단 문제 영역에서 해당 검사의 개정과 실제 진단을 간단히 보여준다.
    pub(super) fn render_preview(&self, project: &Project) -> Div
    {
        let Some(revision) = self.revision() else
        {
            return div().child(label("job-dock-problem-empty", "검사한 입력이 없습니다.".to_owned()));
        };
        let rows = self.rows();
        let status = if revision == project.head()
        {
            let count = self.report.as_ref().and_then(|report| report["diagnostic_count"].as_u64()).unwrap_or_default();
            format!("{} 검사 · {count}건", PURPOSES[self.purpose].2)
        }
        else
        {
            format!("이전 검사 · 개정 {revision}")
        };
        div().flex().flex_col().gap_1().child(label("problem-preview-status", status))
            .children(rows.iter().take(2).enumerate().map(|(index, row)|
                label(format!("problem-preview-{index}"), diagnostic_title(row))))
    }

    /// @brief 실제 검사 결과와 대상 선택, 현재 편집 개정을 같은 화면에 연결한다.
    pub(super) fn render(&self, project: &Project, drawing: &Drawing, visibility: &LayerVisibility,
        cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().w_full().flex().flex_col().gap_2().child(section_title("문제와 위치 이동"))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("problems-check", "현재 입력 검사", 24).track_focus(&self.check_focus)
                    .on_click(cx.listener(|workspace, _, _, cx| workspace.check_problems(cx))))
                .children(PURPOSES.into_iter().enumerate().map(|(index, (_, id, title))| {
                    control(id, title, 25 + index as isize).aria_selected(index == self.purpose)
                        .when(index == self.purpose, |button| button.bg(rgb(0xdceaf8)))
                        .on_click(cx.listener(move |workspace, _, window, cx| {
                            if let Some(view) = workspace.problems.as_mut()
                            {
                                if view.purpose != index
                                {
                                    view.purpose = index;
                                    view.report = None;
                                    view.selected = None;
                                    view.offset = 0;
                                }
                                view.check_focus.focus(window, cx);
                                workspace.error = None;
                                cx.notify();
                            }
                        }))
                })));
        let (Some(report), Some(revision)) = (&self.report, self.revision()) else
        {
            return panel.child(label("problems-no-report", "검사한 입력이 없습니다.".to_owned()));
        };
        let current = revision == project.head();
        let rows = self.rows();
        let count = report["diagnostic_count"].as_u64().unwrap_or_default();
        let status = if current
        {
            format!("{} 입력 진단 {count}건 · 개정 {revision}", PURPOSES[self.purpose].2)
        }
        else
        {
            format!("이전 검사 개정 {revision} · 현재 편집 개정 {}", project.head())
        };
        panel = panel.child(div().id("problems-status").accessibility_id("problems-status").role(Role::Status)
            .aria_label(status.clone()).child(status))
            .when(report["diagnostics_truncated"] == true, |panel| panel.child(label(
                "problems-truncated", format!("이 검사에서 처음 {}건을 표시합니다.", rows.len()))));
        if rows.is_empty()
        {
            return panel.child(label("problems-empty", "검사에서 차단 입력이 보고되지 않았습니다.".to_owned()));
        }
        let end = (self.offset + PAGE_SIZE).min(rows.len());
        let list = div().min_w_0().flex_1().flex().flex_col().gap_1()
            .children(rows[self.offset..end].iter().enumerate().map(|(index, row)| {
                let position = self.offset + index;
                let selected = self.selected == Some(position);
                let mut targets = visible_targets(row, drawing, visibility);
                let target = targets.next().filter(|_| targets.next().is_none());
                named_control(format!("problems-row-{position}"), diagnostic_title(row), 28 + index as isize)
                    .aria_selected(selected).when(selected, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |workspace, event: &ClickEvent, window, cx| {
                        if let Some(view) = workspace.problems.as_mut()
                        {
                            view.selected = Some(position);
                            workspace.error = None;
                        }
                        let jump = match event
                        {
                            ClickEvent::Keyboard(event) => event.button == KeyboardButton::Enter,
                            ClickEvent::Mouse(event) => event.up.click_count == 2,
                            _ => false,
                        };
                        if let Some(id) = target.filter(|_| jump && current)
                        {
                            workspace.locate_problem(revision, id, window, cx);
                        }
                        cx.notify();
                    }))
            }));
        let context = self.selected.and_then(|index| rows.get(index)).map(|row| {
            let fields = row["field_paths"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>();
            let targets = visible_targets(row, drawing, visibility);
            div().w(relative(0.37)).min_w_0().flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
                .child(section_title("검사 문맥"))
                .child(label("problems-input-revision", format!("검사 개정 {revision}")))
                .child(label("problems-current-revision", format!("현재 편집 개정 {}", project.head())))
                .when(!fields.is_empty(), |panel| panel.child(label("problems-fields", fields.join(" · "))))
                .when_some(limit_values(row), |panel, values| panel.child(label("problems-limits", values)))
                .when(current, |panel| panel.children(targets.enumerate().map(|(index, id)| {
                    let title = drawing.name(id).map_or_else(|| id.to_string(), str::to_owned);
                    named_control(format!("problems-locate-{id}"), format!("{title} 위치로 이동"), 40 + index as isize)
                        .on_click(cx.listener(move |workspace, _, window, cx| workspace.locate_problem(revision, id, window, cx)))
                })))
        });
        panel.child(div().flex().gap_3().items_start().child(list).children(context))
            .child(div().flex().gap_2()
                .when(self.offset > 0, |line| line.child(page_button("problems-prev", "이전 문제", 36,
                    self.offset - PAGE_SIZE, cx)))
                .when(end < rows.len(), |line| line.child(page_button("problems-next", "다음 문제", 37, end, cx))))
    }
}

impl Workspace
{
    /// @brief 하단 문제 탭에서 기존 검사 기록과 검사 버튼을 연다.
    pub(super) fn open_problems(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.cancel_board_drag(cx);
        self.pane = Pane::Problems;
        self.job_dock = JobDock::Problems;
        let view = self.problems.get_or_insert_with(|| ProblemView::new(cx));
        view.check_focus.focus(window, cx);
        self.error = None;
        self.scroll.set_offset(Default::default());
        cx.notify();
    }

    /// @brief 현재 개정의 목적별 입력 검사를 실행하고 조회 화면을 갱신한다.
    fn check_problems(&mut self, cx: &mut Context<Self>)
    {
        if let Some(view) = self.problems.as_mut()
        {
            match self.project.desktop_design_problems(PURPOSES[view.purpose].0)
            {
                Ok(report) =>
                {
                    view.report = Some(report);
                    view.offset = 0;
                    view.selected = None;
                    self.error = None;
                }
                Err(error) => self.error = Some(error.to_string()),
            }
            cx.notify();
        }
    }

    /// @brief 검사 당시와 같은 개정에서 표시 중인 객체만 평면 설계에서 선택한다.
    fn locate_problem(&mut self, revision: Uuid, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.project.head() != revision || !self.drawing.has_entity(id) || !self.drawing.shows_entity(id, &self.visibility)
        {
            self.error = Some("현재 표시와 개정으로 다시 검사하십시오.".to_owned());
            cx.notify();
            return;
        }
        if self.geometry_draft.is_some() || self.geometry_properties.is_some()
        {
            self.error = Some("설계 화면에서 열린 형상 편집을 마친 뒤 위치를 여십시오.".to_owned());
            cx.notify();
            return;
        }
        self.cancel_board_drag(cx);
        self.selected = Some(id);
        self.pane = Pane::Design;
        self.error = None;
        self.scroll.scroll_to_top_of_item(3);
        if let Some(focus) = self.board_edit.focus.as_ref()
        {
            focus.focus(window, cx);
        }
        cx.notify();
    }
}

/// @brief 검사 대상으로 실제 기록된 표시 중 기판 객체를 찾는다.
fn visible_targets<'a>(row: &'a Value, drawing: &'a Drawing, visibility: &'a LayerVisibility) -> impl Iterator<Item = Uuid> + 'a
{
    row["entity_ids"].as_array().into_iter().flatten().filter_map(Value::as_str)
        .filter_map(|id| Uuid::parse_str(id).ok())
        .filter(|id| drawing.has_entity(*id) && drawing.shows_entity(*id, visibility))
}

/// @brief 원래 진단 등급과 코드, 설명을 접근성 이름에 함께 제공한다.
fn diagnostic_title(row: &Value) -> String
{
    let severity = match row["severity"].as_str()
    {
        Some("blocking") => "차단",
        Some("warning") => "경고",
        _ => "진단",
    };
    let code = row["code"].as_str().unwrap_or("미기록");
    let message = row["message_ko"].as_str().unwrap_or("진단 내용이 기록되지 않았습니다.");
    let rule = row["details"]["rule"].as_str().or_else(|| row["field_paths"][0].as_str()
        .and_then(|field| field.rsplit('.').next()));
    rule.map_or_else(|| format!("{severity} · {code} · {message}"),
        |rule| format!("{severity} · {code} · {rule} · {message}"))
}

/// @brief 원래 검사에 단위와 실제 측정값·한계가 기록된 경우만 표시한다.
fn limit_values(row: &Value) -> Option<String>
{
    let details = &row["details"];
    let measured = details["measured"].as_f64()?;
    let limit = details["limit"].as_f64()?;
    let unit = details["unit"].as_str()?;
    Some(format!("측정 {measured} {unit} · 한계 {limit} {unit}"))
}

fn page_button(id: &'static str, title: &'static str, order: isize, offset: usize, cx: &mut Context<Workspace>)
    -> gpui::Stateful<Div>
{
    control(id, title, order).on_click(cx.listener(move |workspace, _, window, cx| {
        if let Some(view) = workspace.problems.as_mut()
        {
            view.offset = offset;
            view.selected = None;
            view.check_focus.focus(window, cx);
            workspace.scroll.set_offset(Default::default());
            cx.notify();
        }
    }))
}
