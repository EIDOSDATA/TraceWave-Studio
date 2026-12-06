//! @brief 현재 개정의 설계 입력 진단을 조회하고 실제 기판 객체로 이동한다.

use gpui::{ClickEvent, Context, Div, FocusHandle, KeyboardButton, Role, Window, div, prelude::*, relative, rgb};
use serde_json::Value;
use tracewave_core::{DesktopRuleInput, Project};
use uuid::Uuid;

use super::{Pane, Workspace, control, geometry_properties::has_geometry_input, job_view::JobDock, label,
    named_control, named_control_frame, section_title};
use crate::board_scene::{Drawing, LayerVisibility};

pub(super) mod rule_editor;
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

pub(super) struct ProblemView
{
    purpose: usize,
    report: Option<Value>,
    inputs: Vec<Option<ProblemInput>>,
    rule_editor: Option<RuleEditor>,
    selected: Option<usize>,
    offset: usize,
    check_focus: FocusHandle,
}

impl ProblemView
{
    fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self { purpose: 0, report: None, inputs: Vec::new(), rule_editor: None, selected: None, offset: 0,
            check_focus: cx.focus_handle().tab_index(28).tab_stop(true) }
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
            let counts = self.report.as_ref().map(problem_counts).unwrap_or_default();
            format!("{} 검사 · {counts}", PURPOSES[self.purpose].2)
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
        if let Some(editor) = &self.rule_editor
        {
            return editor.render(cx);
        }
        let mut panel = div().w_full().flex().flex_col().gap_2().child(section_title("문제와 위치 이동"))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("problems-check", "현재 입력 검사", 28).track_focus(&self.check_focus)
                    .on_click(cx.listener(|workspace, _, _, cx| workspace.check_problems(cx))))
                .children(PURPOSES.into_iter().enumerate().map(|(index, (_, id, title))| {
                    control(id, title, 29 + index as isize).aria_selected(index == self.purpose)
                        .when(index == self.purpose, |button| button.bg(rgb(0xdceaf8)))
                        .on_click(cx.listener(move |workspace, _, window, cx| {
                            if let Some(view) = workspace.problems.as_mut()
                            {
                                if view.purpose != index
                                {
                                    view.purpose = index;
                                    view.report = None;
                                    view.inputs.clear();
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
        let status = if current
        {
            format!("{} 입력 · {} · 개정 {revision}", PURPOSES[self.purpose].2, problem_counts(report))
        }
        else
        {
            format!("이전 검사 개정 {revision} · 현재 편집 개정 {}", project.head())
        };
        panel = panel.child(div().id("problems-status").accessibility_id("problems-status").role(Role::Status)
            .aria_label(status.clone()).child(status))
            .when_some(report["rule_check_error"].as_str(), |panel, message| panel.child(
                div().id("problems-rules-error").accessibility_id("problems-rules-error").role(Role::Alert)
                    .aria_label(message.to_owned()).child(message.to_owned())))
            .when(report["diagnostics_truncated"] == true, |panel| panel.child(label(
                "problems-truncated", format!("이 검사에서 처음 {}건을 표시합니다.", rows.len()))));
        if rows.is_empty()
        {
            return panel.child(label("problems-empty", "표시할 검사 문제가 없습니다.".to_owned()));
        }
        let end = (self.offset + PAGE_SIZE).min(rows.len());
        let revision_short = revision.simple().to_string();
        let list = div().min_w_0().flex_1().flex().flex_col().gap_1()
            .child(div().id("problems-columns").accessibility_id("problems-columns").role(Role::Group)
                .aria_label("상태, 대상, 이유, 검사 입력, 행동").px_2().py_1().bg(rgb(0xe8eff7))
                .child(problem_columns(["상태", "대상", "이유", "검사 입력", "행동"])))
            .children(rows[self.offset..end].iter().enumerate().map(|(index, row)| {
                let position = self.offset + index;
                let selected = self.selected == Some(position);
                let input = self.inputs.get(position).and_then(Option::as_ref).cloned();
                let mut targets = visible_targets(row, drawing, visibility);
                let first = targets.next();
                let multiple = targets.next().is_some();
                let target = first.filter(|_| !multiple);
                let subject = problem_subject(row, drawing);
                let action = match (current, input.is_some(), first.is_some(), multiple)
                {
                    (false, _, _, _) => "재검사",
                    (true, true, _, _) => "입력란 이동",
                    (true, false, true, true) => "대상 선택",
                    (true, false, true, false) => "위치 이동",
                    _ => "상세",
                };
                let title = format!("{} · 대상 {subject} · 검사 개정 {revision} · {action}", diagnostic_title(row));
                named_control_frame(format!("problems-row-{position}"), title, 32 + index as isize)
                    .aria_selected(selected).when(selected, |button| button.bg(rgb(0xdceaf8)))
                    .child(problem_columns([severity(row), &subject, message(row), &revision_short[..8], action]))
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
                        if jump && !current
                        {
                            if let Some(view) = workspace.problems.as_ref()
                            {
                                view.check_focus.focus(window, cx);
                            }
                            workspace.check_problems(cx);
                            return;
                        }
                        if jump
                        {
                            if let Some(input) = &input
                            {
                                workspace.open_problem_input(revision, input, window, cx);
                                return;
                            }
                            if let Some(id) = target
                            {
                                workspace.locate_problem(revision, id, window, cx);
                            }
                        }
                        cx.notify();
                    }))
            }));
        let context = self.selected.and_then(|index| rows.get(index).map(|row| (index, row))).map(|(index, row)| {
            let input = current.then(|| self.inputs.get(index).and_then(Option::as_ref).cloned()).flatten();
            let fields = row["field_paths"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>();
            let targets = visible_targets(row, drawing, visibility);
            div().w(relative(0.37)).min_w_0().flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
                .child(section_title("검사 문맥"))
                .child(label("problems-input-revision", format!("검사 개정 {revision}")))
                .child(label("problems-current-revision", format!("현재 편집 개정 {}", project.head())))
                .when(!fields.is_empty(), |panel| panel.child(label("problems-fields", fields.join(" · "))))
                .when_some(limit_values(row), |panel, values| panel.child(label("problems-limits", values)))
                .when_some(input, |panel, input| {
                    let id = match input
                    {
                        ProblemInput::Geometry(_) => "problems-open-geometry-input",
                        ProblemInput::Rule(_) => "problems-open-rule-input",
                    };
                    panel.child(control(id, "입력란으로 이동", 42).on_click(cx.listener(
                        move |workspace, _, window, cx| workspace.open_problem_input(revision, &input, window, cx))))
                })
                .when(current, |panel| panel.children(targets.enumerate().map(|(index, id)| {
                    let title = drawing.name(id).map_or_else(|| id.to_string(), str::to_owned);
                    named_control(format!("problems-locate-{id}"), format!("{title} 위치로 이동"), 43 + index as isize)
                        .on_click(cx.listener(move |workspace, _, window, cx| workspace.locate_problem(revision, id, window, cx)))
                })))
        });
        panel.child(div().flex().gap_3().items_start().child(list).children(context))
            .child(div().flex().gap_2()
                .when(self.offset > 0, |line| line.child(page_button("problems-prev", "이전 문제", 40,
                    self.offset - PAGE_SIZE, cx)))
                .when(end < rows.len(), |line| line.child(page_button("problems-next", "다음 문제", 41, end, cx))))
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
        if let Some(editor) = &view.rule_editor
        {
            editor.focus(window, cx);
        }
        else
        {
            view.check_focus.focus(window, cx);
        }
        self.error = None;
        self.scroll.set_offset(Default::default());
        cx.notify();
    }

    /// @brief 현재 개정의 목적별 입력 검사를 실행하고 조회 화면을 갱신한다.
    fn check_problems(&mut self, cx: &mut Context<Self>)
    {
        if let Some(view) = self.problems.as_mut()
        {
            let result = self.project.desktop_design_problems(PURPOSES[view.purpose].0).and_then(|report| {
                let document = self.project.read_revision(self.project.head())?;
                let inputs = report["diagnostics"].as_array().into_iter().flatten()
                    .map(|row| problem_input(row, &document)).collect();
                Ok((report, inputs))
            });
            match result
            {
                Ok((report, inputs)) =>
                {
                    view.report = Some(report);
                    view.inputs = inputs;
                    view.offset = 0;
                    view.selected = None;
                    self.error = None;
                }
                Err(error) => self.error = Some(error.to_string()),
            }
            cx.notify();
        }
    }

    /// @brief 검사 경로에 대응하는 도체 속성 또는 제한 수량을 연다.
    fn open_problem_input(&mut self, revision: Uuid, input: &ProblemInput, window: &mut Window, cx: &mut Context<Self>)
    {
        match input
        {
            ProblemInput::Geometry(input) => self.open_geometry_input_from_problem(
                revision, input.geometry, &input.field, window, cx),
            ProblemInput::Rule(input) => self.open_rule_input_from_problem(revision, *input, window, cx),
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
        self.locate_board_entity(id, window, cx);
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
        if self.geometry_draft.is_some() || self.geometry_properties.is_some()
        {
            self.error = Some("설계 화면에서 열린 형상 편집을 마친 뒤 위치를 여십시오.".to_owned());
            cx.notify();
            return;
        }
        self.cancel_board_drag(cx);
        self.board_edit.clear_checked_location();
        self.selected = Some(id);
        self.pane = Pane::Design;
        self.error = None;
        self.scroll.scroll_to_top_of_item(3);
        if let Some(focus) = self.board_edit.focus.as_ref().or(self.design_tab_focus.as_ref())
        {
            focus.focus(window, cx);
        }
        cx.notify();
    }
}

/// @brief 진단이 직접 가리키는 경우에만 편집 입력을 제공한다.
fn problem_input(row: &Value, document: &Value) -> Option<ProblemInput>
{
    if let Some(input) = geometry_input(row, document)
    {
        return Some(ProblemInput::Geometry(input));
    }
    row["field_paths"].as_array()?.iter().filter_map(Value::as_str)
        .find_map(|path| DesktopRuleInput::from_path(document, path)).map(ProblemInput::Rule)
}

/// @brief 검사 경로를 현재 문서의 직접 입력 수량과 대조한다.
fn geometry_input(row: &Value, document: &Value) -> Option<GeometryInput>
{
    row["field_paths"].as_array()?.iter().filter_map(Value::as_str).find_map(|path| {
        let (owner, field) = path.strip_prefix("geometry.")?.split_once('.')?;
        let geometry = Uuid::parse_str(owner).ok()?;
        let shape = document["geometry"].as_array()?.iter().find(|shape| shape["id"] == owner)?;
        let path = field.replace('[', ".").replace(']', "");
        let key = format!("{path}.value");
        if !has_geometry_input(&key)
        {
            return None;
        }
        let value = path.split('.').try_fold(shape, |value, segment| match segment.parse::<usize>()
        {
            Ok(index) => value.get(index),
            Err(_) => value.get(segment),
        })?;
        value.get("value_si")?;
        Some(GeometryInput { geometry, field: key })
    })
}

/// @brief 검사 대상으로 실제 기록된 표시 중 기판 객체를 찾는다.
fn visible_targets<'a>(row: &'a Value, drawing: &'a Drawing, visibility: &'a LayerVisibility) -> impl Iterator<Item = Uuid> + 'a
{
    row["entity_ids"].as_array().into_iter().flatten().filter_map(Value::as_str)
        .filter_map(|id| Uuid::parse_str(id).ok())
        .filter(|id| drawing.has_entity(*id) && drawing.shows_entity(*id, visibility))
}

/// @brief 차단 입력의 수와 실제로 평가할 수 없었던 규칙 수를 표시한다.
fn problem_counts(report: &Value) -> String
{
    let blocked = report["blocking_count"].as_u64().unwrap_or_default();
    report["not_evaluated_count"].as_u64().map_or_else(|| format!("차단 {blocked}건 · 미평가 집계 없음"),
        |pending| format!("차단 {blocked}건 · 미평가 {pending}건"))
}

/// @brief 원래 규칙에서 실제로 판정한 진단 등급이다.
fn severity(row: &Value) -> &'static str
{
    match row["severity"].as_str()
    {
        Some("blocking") => "차단",
        Some("warning") if row["details"]["status"] == "not_evaluated" => "미평가",
        Some("warning") => "경고",
        _ => "진단",
    }
}

fn message(row: &Value) -> &str
{
    row["message_ko"].as_str().unwrap_or("진단 내용이 기록되지 않았습니다.")
}

/// @brief 원래 진단 등급과 코드, 설명을 접근성 이름에 함께 제공한다.
fn diagnostic_title(row: &Value) -> String
{
    let severity = severity(row);
    let code = row["code"].as_str().unwrap_or("미기록");
    let message = message(row);
    let rule = row["details"]["rule"].as_str().or_else(|| row["field_paths"][0].as_str()
        .and_then(|field| field.rsplit('.').next()));
    rule.map_or_else(|| format!("{severity} · {code} · {message}"),
        |rule| format!("{severity} · {code} · {rule} · {message}"))
}

/// @brief 검사에 연결한 도형 이름을 우선 표시하고 입력 경로로 대체한다.
fn problem_subject(row: &Value, drawing: &Drawing) -> String
{
    let names = row["entity_ids"].as_array().into_iter().flatten().filter_map(Value::as_str)
        .filter_map(|id| Uuid::parse_str(id).ok()).filter_map(|id| drawing.name(id)).collect::<Vec<_>>();
    if names.is_empty()
    {
        row["details"]["rule"].as_str().or_else(|| row["field_paths"][0].as_str()
            .and_then(|field| field.rsplit('.').next())).unwrap_or("공통 입력").to_owned()
    }
    else
    {
        names.join(" / ")
    }
}

/// @brief 승인 시안의 머리글과 문제 행에 같은 열 폭을 적용한다.
fn problem_columns([status, target, reason, revision, action]: [&str; 5]) -> Div
{
    div().w_full().flex().items_start().gap_2().text_sm()
        .child(div().w(relative(0.13)).min_w_0().child(status.to_owned()))
        .child(div().w(relative(0.23)).min_w_0().child(target.to_owned()))
        .child(div().flex_1().min_w_0().child(reason.to_owned()))
        .child(div().w(relative(0.15)).min_w_0().child(revision.to_owned()))
        .child(div().w(relative(0.16)).min_w_0().child(action.to_owned()))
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

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    #[test]
    fn only_direct_quantity_problems_open_geometry_inputs()
    {
        let id = Uuid::from_u128(3);
        let document = json!({"geometry":[{"id":id,"width":{"value_si":null},
            "start":[{"parameter_id":Uuid::from_u128(4)},{"value_si":null}]}]});
        let path = |field: &str| json!({"field_paths":[format!("geometry.{id}.{field}")]});
        let input = geometry_input(&path("width"), &document).expect("직접 선폭 입력");
        assert_eq!(input.geometry, id);
        assert_eq!(input.field, "width.value");
        assert!(geometry_input(&path("start[0]"), &document).is_none());
        assert_eq!(geometry_input(&path("start[1]"), &document).unwrap().field, "start.1.value");
    }
}
