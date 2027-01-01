//! @brief 저장한 통합 검사에서 목표·범위별 원문과 당시 입력 경로를 복원한다.

use super::{RULE_INCLUSIONS, TargetBandView, Workspace, control, label, named_control, rows, section_title, text, uuid};
use super::history::{CheckHistory, RuleInputs};
use super::target_constraints::{ParameterField, number};
use crate::{board_scene::Coordinate, workspace::{named_control_frame, navigation_control, problems_view::rule_editor::RuleEditor}};
use crate::workspace::FocusTarget;
use gpui::{ClipboardItem, Context, Div, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::{DesktopRuleInput, Error, Project, Result};
use uuid::Uuid;

mod actions;
mod editor;
mod report;
mod table;

pub(super) use report::check_location;
use report::{Entry, RowKey, conductors, related_input, rule_name, subject, verdict};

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

/// @brief 문제 요약과 선택 행 JSON은 클립보드에서 구별한다.
#[derive(Clone, Copy)]
enum CopyKind
{
    Summary,
    Original,
}

/// @brief 한 번에 선택된 보고서와 현재 표시하는 문제 페이지만 유지한다.
pub(in crate::workspace) struct RuleResults
{
    open: bool,
    from_constraints: bool,
    target: Option<Uuid>,
    scope: usize,
    history: CheckHistory<RuleInputs>,
    include_passed: bool,
    offset: usize,
    selected: Option<String>,
    page_request: Uuid,
    selection_request: Uuid,
    editor: Option<RuleEditor>,
    linked_form: Option<LinkedForm>,
    copied: Option<CopyKind>,
    error: Option<String>,
    close: FocusTarget,
    scopes: [FocusTarget; RULE_INCLUSIONS.len()],
    run: FocusTarget,
    older: FocusTarget,
    newer: FocusTarget,
    filter: FocusTarget,
    table: FocusTarget,
    previous: FocusTarget,
    next: FocusTarget,
    rows: [FocusTarget; PAGE],
    locations: [FocusTarget; 10],
    input: FocusTarget,
    copy: FocusTarget,
    original: FocusTarget,
}

impl RuleResults
{
    /// @brief 첫 화면 진입에서 실행과 이력 이동에 별도 초점을 부여한다.
    fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let mut target = |order| FocusTarget::new(order, window, cx);
        Self
        {
            open: false,
            from_constraints: false,
            target: None,
            scope: 0,
            history: CheckHistory::empty(Project::desktop_saved_rule_results),
            include_passed: false,
            offset: 0,
            selected: None,
            page_request: Uuid::new_v4(),
            selection_request: Uuid::new_v4(),
            editor: None,
            linked_form: None,
            copied: None,
            error: None,
            close: target(70),
            scopes: std::array::from_fn(|index| target(71 + index as isize)),
            run: target(74),
            older: target(75),
            newer: target(76),
            filter: target(77),
            table: target(78),
            previous: target(79),
            next: target(80),
            rows: std::array::from_fn(|index| target(81 + index as isize)),
            locations: std::array::from_fn(|index| target(90 + index as isize)),
            input: target(100),
            copy: target(101),
            original: target(102),
        }
    }

    /// @brief 연결된 편집 화면을 닫으면 기존 검사 표로 복귀한다.
    pub(in crate::workspace) fn is_open(&self) -> bool
    {
        self.open
    }

    /// @brief 같은 페이지로 되돌아와도 숨기기 전의 행과 상세 명령은 다시 연결하지 않는다.
    fn renew_page(&mut self)
    {
        self.page_request = Uuid::new_v4();
        self.selection_request = self.page_request;
    }

    /// @brief 이전 보고서의 선택 행과 복사 성공 표시를 지운다.
    fn reset_rows(&mut self)
    {
        self.renew_page();
        self.offset = 0;
        self.selected = None;
        self.copied = None;
        self.error = None;
    }

    /// @brief 재검사 없이 해당 범위의 저장 개정을 우선한다.
    fn reload(&mut self, project: &Project)
    {
        self.history = CheckHistory::integrated(project, self.target, RULE_INCLUSIONS[self.scope].0);
        self.reset_rows();
    }

    /// @brief 원문 또는 입력 경로 복원에 실패하면 검사 상세를 열지 않는다.
    fn entry(&self) -> Option<Entry<'_>>
    {
        Some(Entry
        {
            id: self.history.report_id()?,
            request: self.selection_request,
            report: self.history.report.as_ref()?,
            inputs: self.history.evidence.as_ref()?,
            scope: self.scope,
        })
    }

    /// @brief 검사 실행과 기존 원문 조회를 분리하고 미저장 상태를 명시한다.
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
            .child(section_title("설계 규칙 검사 결과"))
            .child(label("rule-results-current", format!("저장 개정 {saved} · 현재 편집 개정 {head}")))
            .child(div().id("rule-results-navigation").flex().flex_wrap().gap_2()
                .child(self.close.track(control("rule-results-close", "닫기", 70)
                    .on_click(cx.listener(|view, _, window, cx| view.close_rule_results(window, cx)))))
                .children(RULE_INCLUSIONS.into_iter().enumerate().map(|(index, (key, title))|
                {
                    let target = &self.scopes[index];
                    let button = navigation_control(format!("rule-results-scope-{key}"), title, 71 + index as isize, self.scope == index)
                        .on_click(cx.listener(move |view, _, _, cx| view.select_rule_results_scope(index, cx)));
                    target.track(button)
                }))
                .when(head == saved, |row| row.child(self.run.track(control("rule-results-run", "현재 개정 검사", 74)
                    .on_click(cx.listener(|view, _, window, cx| view.run_rule_results(window, cx))))))
                .child(self.history_controls(cx)))
            .when(head != saved, |panel| panel.child(label("rule-results-unsaved",
                "현재 편집 개정을 저장한 뒤 다시 검사할 수 있습니다.".to_owned())))
            .when_some(self.error.as_deref(), |panel, error| panel.child(rule_error(error)));
        if let Some(warning) = &self.history.warning
        {
            return panel.child(label("rule-results-warning", warning.clone()).role(Role::Alert)
                .aria_label(warning.clone()).text_color(rgb(0x942b1b)).bg(rgb(0xfff2e7)).p_2());
        }
        let Some(entry) = self.entry() else
        {
            return panel.child(label("rule-results-empty", "이 목표와 도체 범위에 저장한 검사가 없습니다.".to_owned()));
        };
        let report = entry.report;
        let current = entry.current(saved, head);
        let state = if current.is_some()
        {
            "검사 개정"
        }
        else
        {
            "이전 검사 개정"
        };
        let target = self.target.map_or("전체 목표", |id| report["object_labels"][id.to_string()].as_str().unwrap_or("저장 목표"));
        let counts = &report["counts"];
        panel.child(div().id("rule-results-report").accessibility_id("rule-results-report")
            .role(Role::Group).aria_label("설계 규칙의 검사 기준과 판정").flex().flex_col().gap_2()
            .child(label("rule-results-revision", format!("{state} {} · {target} · {}",
                text(&report["revision_id"]), RULE_INCLUSIONS[entry.scope].1)))
            .child(label("rule-results-counts", format!("만족 {} · 위반 {} · 미평가 {} · 적용 안 함 {}",
                counts["passed"], counts["failed"], counts["not_evaluated"], counts["not_applicable"])))
            .when(current.is_none(), |panel| panel.child(label("rule-results-read-only",
                "검사 당시의 기록입니다. 복사할 수 있으며 관련 입력과 기판 이동은 현재 개정에서만 사용할 수 있습니다.".to_owned())
                .bg(rgb(0xfff7e7)).text_color(rgb(0x7c460b)).p_2()))
            .child(self.render_table(&entry, current, cx)))
    }

    /// @brief 손상된 검사 원문에서도 이웃 보고서로 이동할 수 있다.
    fn history_controls(&self, cx: &mut Context<Workspace>) -> Div
    {
        let (position, count) = self.history.position();
        let Some(id) = self.history.report_id() else
        {
            return div();
        };
        let older = id.to_owned();
        let newer = id.to_owned();
        let filter = if self.include_passed
        {
            "문제만 보기"
        }
        else
        {
            "모든 판정 보기"
        };
        div().flex().flex_wrap().gap_2().items_center()
            .child(label("rule-results-position", format!("저장된 검사 {}번 · 총 {count}건", position + 1)))
            .when(position > 0, |row| row.child(self.older.track(control("rule-results-older", "이전 검사", 75)
                .on_click(cx.listener(move |view, _, window, cx| view.show_rule_report(&older, position - 1, window, cx))))))
            .when(position + 1 < count, |row| row.child(self.newer.track(control("rule-results-newer", "다음 검사", 76)
                .on_click(cx.listener(move |view, _, window, cx| view.show_rule_report(&newer, position + 1, window, cx))))))
            .when(self.history.report.is_some(), |row| row.child(self.filter.track(
                control("rule-results-show-all", filter, 77)
                .on_click(cx.listener(|view, _, _, cx|
                {
                    if let Some(results) = &mut view.rule_results
                    {
                        results.include_passed = !results.include_passed;
                        results.reset_rows();
                        cx.notify();
                    }
                })))))
    }
}

/// @brief 입력 오류와 저장 이력의 손상 경고는 다른 접근성 ID를 쓴다.
fn rule_error(error: &str) -> gpui::Stateful<Div>
{
    div().id("rule-results-error").accessibility_id("rule-results-error")
        .role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())
}
