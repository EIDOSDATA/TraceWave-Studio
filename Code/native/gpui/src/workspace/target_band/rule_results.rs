//! @brief 한 저장 개정의 기판·연결·제조 규칙 검사 결과를 원래 증거와 함께 탐색한다.

use super::{RULE_INCLUSIONS, TargetBandView, Workspace, control, label, named_control, rows, section_title, text, uuid};
use super::target_constraints::{ParameterField, number};
use crate::{board_scene::Coordinate, workspace::{named_control_frame, problems_view::rule_editor::RuleEditor}};
use gpui::{ClipboardItem, Context, Div, FocusHandle, Role, Window, div, prelude::*, relative, rgb};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use tracewave_core::{DesktopRuleInput, Error, Project, Result};
use uuid::Uuid;

const PAGE: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LinkedForm
{
    Parameter,
    Connection,
}

#[derive(Clone, Copy)]
enum Input
{
    Quantity(DesktopRuleInput),
    Parameter { target: Uuid, parameter: Uuid, field: ParameterField },
    Connection(Uuid),
}

struct Entry
{
    target: Option<Uuid>,
    scope: usize,
    report: Value,
    inputs: BTreeMap<String, DesktopRuleInput>,
}

pub(in crate::workspace) struct RuleResults
{
    open: bool,
    from_constraints: bool,
    target: Option<Uuid>,
    scope: usize,
    history: Vec<Entry>,
    shown: Option<usize>,
    include_passed: bool,
    offset: usize,
    selected: Option<String>,
    editor: Option<RuleEditor>,
    linked_form: Option<LinkedForm>,
    copied: bool,
    error: Option<String>,
    run: FocusHandle,
    table: FocusHandle,
    previous: FocusHandle,
    next: FocusHandle,
}

impl RuleResults
{
    fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self { open: false, from_constraints: false, target: None, scope: 0, history: Vec::new(), shown: None,
            include_passed: false, offset: 0, selected: None, editor: None, linked_form: None, copied: false, error: None,
            run: cx.focus_handle().tab_index(74).tab_stop(true), table: cx.focus_handle().tab_index(78).tab_stop(true),
            previous: cx.focus_handle().tab_index(79).tab_stop(true), next: cx.focus_handle().tab_index(80).tab_stop(true) }
    }

    pub(in crate::workspace) fn is_open(&self) -> bool
    {
        self.open
    }

    fn matching_indices(&self) -> impl DoubleEndedIterator<Item = usize> + '_
    {
        self.history.iter().enumerate().filter_map(|(index, entry)| {
            (entry.target == self.target && entry.scope == self.scope).then_some(index)
        })
    }

    fn reset_rows(&mut self)
    {
        self.offset = 0;
        self.selected = None;
        self.copied = false;
        self.error = None;
    }

    fn show_latest(&mut self)
    {
        let latest = self.matching_indices().next_back();
        self.shown = latest;
        self.reset_rows();
    }

    pub(in crate::workspace) fn render(&self, project: &Project, cx: &mut Context<Workspace>) -> Div
    {
        if let Some(editor) = &self.editor
        {
            return div().flex().flex_col().gap_2()
                .child(editor.render_with(Workspace::save_rule_result_input, Workspace::close_rule_result_input, cx))
                .when_some(self.error.as_deref(), |panel, error| panel.child(rule_error(error)));
        }
        let saved = project.saved_revision();
        let head = project.head();
        let panel = div().w_full().flex().flex_col().gap_2()
            .child(section_title("설계 규칙 / 검사 결과"))
            .child(label("rule-results-current", format!("저장 개정 {saved} · 현재 편집 개정 {head}")))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("rule-results-close", "닫기", 70)
                    .on_click(cx.listener(|view, _, window, cx| view.close_rule_results(window, cx))))
                .children(RULE_INCLUSIONS.into_iter().enumerate().map(|(index, (key, title))| {
                    named_control(format!("rule-results-scope-{key}"), title, 71 + index as isize)
                        .role(Role::RadioButton).aria_selected(self.scope == index)
                        .when(self.scope == index, |button| button.bg(rgb(0xdceaf8)))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(results) = &mut view.rule_results
                            {
                                results.scope = index;
                                results.show_latest();
                                cx.notify();
                            }
                        }))
                }))
                .when(head == saved, |row| row.child(control("rule-results-run", "현재 개정 검사", 74)
                    .track_focus(&self.run).on_click(cx.listener(|view, _, window, cx| view.run_rule_results(window, cx))))))
            .when(head != saved, |panel| panel.child(label("rule-results-unsaved",
                "현재 편집 개정을 저장한 뒤 다시 검사할 수 있습니다.".to_owned())))
            .when_some(self.error.as_deref(), |panel, error| panel.child(rule_error(error)));

        let Some(index) = self.shown else
        {
            return panel.child(label("rule-results-empty", "이 범위에서 실행한 검사가 없습니다.".to_owned()));
        };
        let entry = &self.history[index];
        let report = &entry.report;
        let revision = uuid(&report["revision_id"]);
        let current = revision == Some(saved) && saved == head;
        let state = if current { "검사 개정" } else { "이전 검사 개정" };
        let target = entry.target.map_or("전체 목표", |id| report["object_labels"][id.to_string()].as_str().unwrap_or("저장 목표"));
        let counts = &report["counts"];
        let asc = self.matching_indices().find(|next| *next > index);
        let desc = self.matching_indices().rev().find(|prev| *prev < index);
        let history = div().flex().flex_wrap().gap_2()
            .when_some(desc, |row, prior| row.child(control("rule-results-older", "이전 검사", 75)
                .on_click(cx.listener(move |view, _, window, cx| view.show_rule_report(prior, window, cx)))))
            .when_some(asc, |row, later| row.child(control("rule-results-newer", "다음 검사", 76)
                .on_click(cx.listener(move |view, _, window, cx| view.show_rule_report(later, window, cx)))))
            .child(control("rule-results-show-all", if self.include_passed { "문제만 보기" } else { "모든 판정 보기" }, 77)
                .on_click(cx.listener(|view, _, _, cx| {
                    if let Some(results) = &mut view.rule_results
                    {
                        results.include_passed = !results.include_passed;
                        results.reset_rows();
                        cx.notify();
                    }
                })));
        panel.child(div().id("rule-results-report").accessibility_id("rule-results-report")
            .role(Role::Group).aria_label("설계 규칙의 검사 기준과 판정").flex().flex_col().gap_2()
            .child(label("rule-results-revision", format!("{state} {} · {target} · {}",
                text(&report["revision_id"]), RULE_INCLUSIONS[entry.scope].1)))
            .child(label("rule-results-counts", format!("만족 {} · 위반 {} · 미평가 {} · 적용 안 함 {}",
                counts["passed"], counts["failed"], counts["not_evaluated"], counts["not_applicable"])))
            .child(history)
            .child(self.render_table(entry, revision.filter(|_| current), cx)))
    }

    fn render_table(&self, entry: &Entry, current: Option<Uuid>, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let report = &entry.report;
        let checks = report_rows(report, self.include_passed);
        let total = report[if self.include_passed { "check_count" } else { "issue_count" }].as_u64().unwrap_or_default();
        let table = div().id("rule-results-table").accessibility_id("rule-results-table")
            .role(Role::Group).aria_label("상태, 검사 종류, 대상, 설명, 동작").track_focus(&self.table)
            .focus(|style| style.border_color(rgb(0x125ca5))).border_1().border_color(rgb(0xd0d8e3))
            .p_2().flex().flex_col().gap_1()
            .when((checks.len() as u64) < total, |table| table.child(label("rule-results-truncated",
                format!("검사에서 기록한 {total}건 중 {}건을 표시할 수 있습니다.", checks.len()))));
        if checks.is_empty()
        {
            return table.child(label("rule-results-no-rows", if total == 0 { "표시할 판정이 없습니다." } else { "표시할 판정 행이 생략됐습니다." }.to_owned()));
        }
        let end = (self.offset + PAGE).min(checks.len());
        let page = &checks[self.offset..end];
        let selected = self.selected.as_deref().and_then(|id| page.iter().find(|row| row["id"] == id).copied())
            .unwrap_or(page[0]);
        let title = format!("{}~{} / {}건", self.offset + 1, end, checks.len());
        let controls = div().flex().flex_wrap().gap_2().child(label("rule-results-page", title))
            .when(self.offset > 0, |row| row.child(control("rule-results-previous-page", "이전 페이지", 79)
                .track_focus(&self.previous)
                .on_click(cx.listener(|view, _, window, cx| view.page_rule_results(false, window, cx)))))
            .when(end < checks.len(), |row| row.child(control("rule-results-next-page", "다음 페이지", 80)
                .track_focus(&self.next)
                .on_click(cx.listener(|view, _, window, cx| view.page_rule_results(true, window, cx)))));
        table.child(controls)
            .child(div().px_2().py_1().bg(rgb(0xe8eff7)).child(columns(["상태", "검사 종류", "대상", "설명", "동작"])))
            .children(page.iter().enumerate().map(|(index, row)| {
                let id = text(&row["id"]).to_owned();
                let verdict = verdict(row);
                let rule = rule_name(text(&row["rule"]));
                let subject = subject(row, report);
                let message = text(&row["message"]);
                let action = match (current.is_some(), related_input(row, entry).is_some(), conductors(row, report).next().is_some())
                {
                    (true, true, true) => "입력 / 2D 위치",
                    (true, true, false) => "관련 입력",
                    (true, false, true) => "2D 위치",
                    _ => "상세",
                };
                let title = format!("{verdict} · {rule} · {subject} · {message} · {action}");
                let active = row["id"] == selected["id"];
                named_control_frame(format!("rule-results-row-{id}"), title, 81 + index as isize)
                    .aria_selected(active).when(active, |button| button.bg(rgb(0xdceaf8)))
                    .child(columns([verdict, rule, &subject, message, action]))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(results) = &mut view.rule_results
                        {
                            results.selected = Some(id.clone());
                            results.copied = false;
                            results.error = None;
                            cx.notify();
                        }
                    }))
            }))
            .child(detail(selected, entry, current, cx))
            .when(self.copied, |table| table.child(div().id("rule-results-copied").accessibility_id("rule-results-copied")
                .role(Role::Status).aria_label("선택 결과를 복사했습니다.").child("선택 결과를 복사했습니다.")))
    }
}

fn rule_error(error: &str) -> gpui::Stateful<Div>
{
    div().id("rule-results-error").accessibility_id("rule-results-error")
        .role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())
}

/// @brief 검사 행이 명시한 규칙 ID와 객체를 해당 편집 입력으로 연결한다.
fn related_input(row: &Value, entry: &Entry) -> Option<Input>
{
    if let Some(input) = entry.inputs.get(text(&row["id"]))
    {
        return Some(Input::Quantity(*input));
    }
    let field = match text(&row["rule"])
    {
        "parameter_minimum" => ParameterField::Minimum,
        "parameter_maximum" => ParameterField::Maximum,
        "parameter_integer" => ParameterField::Integer,
        "expected_connected" | "expected_isolated" | "expected_parasitic" =>
        {
            return uuid(&row["details"]["connection_id"]).map(Input::Connection);
        }
        _ => return None,
    };
    let [target, parameter] = rows(&row["object_ids"]) else
    {
        return None;
    };
    Some(Input::Parameter { target: uuid(target)?, parameter: uuid(parameter)?, field })
}

fn report_rows(report: &Value, include_passed: bool) -> Vec<&Value>
{
    let mut seen = BTreeSet::new();
    let mut entries = rows(&report["issues"]).iter().chain(rows(&report["checks"])).filter(|row| {
        (include_passed || matches!(row["status"].as_str(), Some("failed" | "not_evaluated")))
            && row["id"].as_str().is_some_and(|id| seen.insert(id))
    }).collect::<Vec<_>>();
    entries.sort_by_key(|row| match row["status"].as_str()
    {
        Some("failed") => 0,
        Some("not_evaluated") => 1,
        Some("passed") => 2,
        _ => 3,
    });
    entries
}

fn verdict(row: &Value) -> &'static str
{
    match row["status"].as_str()
    {
        Some("passed") => "만족",
        Some("failed") => "위반",
        Some("not_evaluated") => "미평가",
        Some("not_applicable") => "적용 안 함",
        _ => "미기록",
    }
}

fn rule_name(key: &str) -> &str
{
    match key
    {
        "geometry_coverage" => "도체 치수",
        "board_containment" => "기판 경계",
        "board_width_max" => "기판 X 최대 크기",
        "board_height_max" => "기판 Y 최대 크기",
        "board_diameter_max" => "원형 기판 최대 지름",
        "board_thickness_max" => "적층 전체 최대 두께",
        "parameter_minimum" => "매개변수 하한",
        "parameter_maximum" => "매개변수 상한",
        "parameter_integer" => "매개변수 정수 조건",
        "expected_connected" => "기대 연결",
        "expected_isolated" => "기대 분리",
        "expected_parasitic" => "기생 도체 분리",
        "different_net_short" => "다른 net의 접촉",
        "net_contact" | "contact_uncertain" => "도체 접촉",
        "minimum_width" => "최소 도체 폭",
        "minimum_clearance" => "다른 net의 최소 간격",
        "minimum_edge_clearance" => "최소 기판 외곽 거리",
        "minimum_tool_hole" => "최소 공구 드릴 지름",
        "minimum_annular_ring" => "최소 환형 링",
        "maximum_via_aspect_ratio" => "최대 비아 종횡비",
        "manufacturing_profile" => "제조 규칙 지정",
        _ => key,
    }
}

fn subject(row: &Value, report: &Value) -> String
{
    let names = rows(&row["object_ids"]).iter().filter_map(|id| {
        let id = id.as_str()?;
        Some(report["object_labels"][id].as_str().unwrap_or(id))
    }).collect::<Vec<_>>();
    if names.is_empty()
    {
        "공통 입력".to_owned()
    }
    else
    {
        names.join(" / ")
    }
}

fn conductors<'a>(row: &'a Value, report: &'a Value) -> impl Iterator<Item = (Uuid, &'a str)> + 'a
{
    rows(&row["object_ids"]).iter().filter_map(|raw| {
        Some((uuid(raw)?, report["conductor_labels"][raw.as_str()?].as_str()?))
    })
}

/// @brief 코어가 실제 계산한 유한한 검사 좌표만 2D 표시로 전달한다.
pub(super) fn check_location(row: &Value) -> Option<Coordinate>
{
    let [x, y] = rows(&row["location_mm"]) else
    {
        return None;
    };
    let point = [x.as_f64()?, y.as_f64()?];
    point.iter().all(|value| value.is_finite()).then_some(point)
}

fn columns([status, rule, target, description, action]: [&str; 5]) -> Div
{
    div().flex().w_full().items_start().gap_2().text_sm()
        .child(div().w(relative(0.10)).min_w_0().child(status.to_owned()))
        .child(div().w(relative(0.20)).min_w_0().child(rule.to_owned()))
        .child(div().w(relative(0.23)).min_w_0().child(target.to_owned()))
        .child(div().flex_1().min_w_0().child(description.to_owned()))
        .child(div().w(relative(0.10)).min_w_0().child(action.to_owned()))
}

fn detail(row: &Value, entry: &Entry, current: Option<Uuid>, cx: &mut Context<Workspace>) -> Div
{
    let report = &entry.report;
    let point = check_location(row);
    let unit = row["unit"].as_str().filter(|unit| *unit != "1").unwrap_or_default();
    let comparison = format!("측정값 {} · 한계 {}", number(&row["measured"], unit).trim_end(), number(&row["limit"], unit).trim_end());
    div().flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
        .child(section_title("선택 검사 상세"))
        .child(label("rule-results-detail", format!("{} · {}", rule_name(text(&row["rule"])), subject(row, report))))
        .child(label("rule-results-message", text(&row["message"]).to_owned()))
        .when(!row["measured"].is_null() || !row["limit"].is_null(), |detail| detail.child(label("rule-results-values", comparison)))
        .when_some(point, |detail, [x, y]| detail.child(label("rule-results-location", format!("검사 위치 · X {x:.4} mm · Y {y:.4} mm"))))
        .children(rows(&row["field_paths"]).iter().enumerate().filter_map(|(index, value)| {
            Some(label(format!("rule-results-path-{index}"), value.as_str()?.to_owned()))
        }))
        .children(rows(&row["source_refs"]).iter().enumerate().filter_map(|(index, value)| {
            Some(label(format!("rule-results-source-{index}"), value.as_str()?.to_owned()))
        }))
        .child(div().flex().flex_wrap().gap_2()
            .when_some(current, |actions, revision| actions
                .children(conductors(row, report).enumerate().map(|(index, (id, name))| {
                    named_control(format!("rule-results-locate-{id}"), format!("{name} 위치"), 90 + index as isize)
                        .aria_label(format!("{name} · 2D 설계에서 찾기 · {id}"))
                        .on_click(cx.listener(move |view, _, window, cx| view.locate_rule_result(revision, id, point, window, cx)))
                }))
                .when_some(related_input(row, entry), |actions, input| {
                    actions.child(control("rule-results-open-input", "관련 입력 열기", 100)
                        .on_click(cx.listener(move |view, _, window, cx| view.open_rule_result_input(revision, input, window, cx))))
                }))
            .child(control("rule-results-copy", "선택 결과 복사", 101).on_click({
                let value = copy_text(row, entry);
                cx.listener(move |view, _, _, cx| view.copy_rule_result(&value, cx))
            })))
}

/// @brief 선택 기준과 원래 수치·출처·대상을 함께 복사한다.
fn copy_text(row: &Value, entry: &Entry) -> String
{
    let report = &entry.report;
    let status = verdict(row);
    let rule = rule_name(text(&row["rule"]));
    let scope = RULE_INCLUSIONS[entry.scope].1;
    let names = subject(row, report);
    let unit = row["unit"].as_str().filter(|unit| *unit != "1").unwrap_or_default();
    let mut lines = vec![
        format!("검사 개정 {}", text(&report["revision_id"])),
        format!("개정 SHA-256 {}", text(&report["revision_hash"])),
        format!("검사 범위 {scope}"),
        format!("{status} · {rule} · {names}"),
        text(&row["message"]).to_owned(),
    ];
    if !row["measured"].is_null() || !row["limit"].is_null()
    {
        let exact = |key| if row[key].is_null() { "미정".to_owned() } else { format!("{} {unit}", row[key]).trim_end().to_owned() };
        lines.push(format!("측정값 {} · 한계 {}", exact("measured"), exact("limit")));
    }
    if let Some([x, y]) = check_location(row)
    {
        lines.push(format!("검사 위치 · X {x} mm · Y {y} mm"));
    }
    for (key, title) in [("object_ids", "대상 ID"), ("field_paths", "입력 경로"), ("source_refs", "출처")]
    {
        lines.extend(rows(&row[key]).iter().filter_map(Value::as_str).map(|value| format!("{title} {value}")));
    }
    lines.join("\n")
}

impl Workspace
{
    pub(super) fn open_rule_results(&mut self, from_constraints: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        let target = self.target_band.as_ref().and_then(TargetBandView::selected);
        let results = self.rule_results.get_or_insert_with(|| RuleResults::new(cx));
        results.open = true;
        results.from_constraints = from_constraints;
        if results.target != target
        {
            results.target = target;
            results.show_latest();
        }
        self.scroll.set_offset(Default::default());
        if self.project.head() == self.project.saved_revision()
        {
            results.run.focus(window, cx);
        }
        cx.notify();
    }

    fn close_rule_results(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(results) = &mut self.rule_results
        {
            results.open = false;
            self.scroll.set_offset(Default::default());
            if let Some(band) = &self.target_band
            {
                let focus = band.constraints.as_ref().filter(|_| results.from_constraints)
                    .map_or(&band.rule_results_focus, |rules| &rules.results_focus);
                focus.focus(window, cx);
            }
            cx.notify();
        }
    }

    fn run_rule_results(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(results) = &mut self.rule_results
        {
            let saved = self.project.saved_revision();
            match self.project.desktop_check_saved_design_rules(saved, results.target, RULE_INCLUSIONS[results.scope].0)
            {
                Ok((report, inputs)) =>
                {
                    let target = results.target;
                    let scope = results.scope;
                    results.history.retain(|entry| entry.target != target || entry.scope != scope || entry.report["revision_id"] != report["revision_id"]);
                    results.history.push(Entry { target, scope, report, inputs });
                    results.show_latest();
                    results.table.focus(window, cx);
                }
                Err(error) => results.error = Some(error.to_string()),
            }
            cx.notify();
        }
    }

    fn show_rule_report(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(results) = &mut self.rule_results
        {
            results.shown = Some(index);
            results.reset_rows();
            results.table.focus(window, cx);
            cx.notify();
        }
    }

    fn page_rule_results(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(results) = &mut self.rule_results
        {
            let Some(index) = results.shown else
            {
                return;
            };
            let length = report_rows(&results.history[index].report, results.include_passed).len();
            if forward && results.offset + PAGE < length
            {
                results.offset += PAGE;
            }
            if !forward
            {
                results.offset = results.offset.saturating_sub(PAGE);
            }
            results.selected = None;
            results.copied = false;
            results.error = None;
            if results.offset == 0
            {
                results.next.focus(window, cx);
            }
            else if results.offset + PAGE >= length
            {
                results.previous.focus(window, cx);
            }
            cx.notify();
        }
    }

    fn open_rule_result_input(&mut self, revision: Uuid, input: Input, window: &mut Window, cx: &mut Context<Self>)
    {
        let opened = self.prepare_rule_result_input(revision, input, window, cx);
        if let Some(results) = &mut self.rule_results
        {
            match opened
            {
                Ok(form) =>
                {
                    results.error = None;
                    results.linked_form = form;
                    results.open = form.is_none();
                }
                Err(error) => results.error = Some(error.to_string()),
            }
            cx.notify();
        }
    }

    fn prepare_rule_result_input(&mut self, revision: Uuid, input: Input, window: &mut Window, cx: &mut Context<Self>)
        -> Result<Option<LinkedForm>>
    {
        if self.project.head() != revision || self.project.saved_revision() != revision
        {
            return Err(Error::Conflict("현재 저장 개정을 다시 검사한 뒤 관련 입력을 여십시오."));
        }
        match input
        {
            Input::Quantity(input) =>
            {
                let fields = self.project.desktop_rule_quantity_fields(revision, input)?;
                let editor = RuleEditor::new(revision, input, &fields, cx)?;
                if let Some(results) = &mut self.rule_results
                {
                    editor.focus(window, cx);
                    results.editor = Some(editor);
                    self.scroll.set_offset(Default::default());
                }
                Ok(None)
            }
            Input::Parameter { target, parameter, field } =>
            {
                self.open_parameter_from_rule_results(revision, target, parameter, field, window, cx)?;
                Ok(Some(LinkedForm::Parameter))
            }
            Input::Connection(id) =>
            {
                self.open_connection_from_rule_results(revision, id, window, cx)?;
                Ok(Some(LinkedForm::Connection))
            }
        }
    }

    pub(super) fn rule_results_linked_to(&self, form: LinkedForm) -> bool
    {
        self.rule_results.as_ref().is_some_and(|results| results.linked_form == Some(form))
    }

    /// @brief 입력을 닫으면 검사 범위와 선택된 검사 행을 복원한다.
    pub(super) fn return_to_rule_results(&mut self, form: LinkedForm, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        let Some(results) = self.rule_results.as_mut().filter(|results| results.linked_form == Some(form)) else
        {
            return false;
        };
        results.open = true;
        results.linked_form = None;
        results.error = None;
        results.copied = false;
        if form == LinkedForm::Parameter && !results.from_constraints
        {
            if let Some(band) = &mut self.target_band
            {
                band.constraints = None;
            }
        }
        self.scroll.set_offset(Default::default());
        results.table.focus(window, cx);
        cx.notify();
        true
    }

    fn save_rule_result_input(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(mut editor) = self.rule_results.as_mut().and_then(|results| results.editor.take()) else
        {
            return;
        };
        match editor.save(self, cx)
        {
            Ok(()) => self.close_rule_result_input(window, cx),
            Err(error) =>
            {
                if let Some(results) = &mut self.rule_results
                {
                    results.editor = Some(editor);
                    results.error = Some(error.to_string());
                    cx.notify();
                }
            }
        }
    }

    fn close_rule_result_input(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(results) = &mut self.rule_results
        {
            results.editor = None;
            results.error = None;
            results.copied = false;
            results.table.focus(window, cx);
            cx.notify();
        }
    }

    fn copy_rule_result(&mut self, value: &str, cx: &mut Context<Self>)
    {
        cx.write_to_clipboard(ClipboardItem::new_string(value.to_owned()));
        if let Some(results) = &mut self.rule_results
        {
            results.copied = true;
            cx.notify();
        }
    }

    fn locate_rule_result(&mut self, revision: Uuid, id: Uuid, point: Option<Coordinate>, window: &mut Window, cx: &mut Context<Self>)
    {
        let error = self.locate_checked_conductor(revision, id, window, cx);
        if error.is_none()
        {
            self.board_edit.mark_checked_location(revision, id, point);
        }
        if let Some(results) = &mut self.rule_results
        {
            results.error = error;
            if results.error.is_some()
            {
                self.scroll.set_offset(Default::default());
            }
            cx.notify();
        }
    }
}
