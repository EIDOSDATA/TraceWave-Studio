//! @brief 문제표와 이동 명령을 본문에 두고 검사한 원본과 현재 편집은 속성에서 대조한다.

use super::*;
use navigation::Action;
use crate::workspace::row_navigation;

impl ProblemView
{
    /// @brief 편집 중에는 선택한 진단을 보존하고 검사나 다른 행의 이동 명령을 감춘다.
    pub(in crate::workspace) fn render(
        &self, project: &Project, drawing: &Drawing, visibility: &LayerVisibility, cx: &mut Context<Workspace>,
    ) -> (Div, Div)
    {
        let properties = self.inspector(project);
        if let Some(editor) = &self.rule_editor
        {
            return (editor.render(cx), properties);
        }
        let page = div().id(format!("problem-page-{}", self.inspection.page)).w_full().min_w_0()
            .child(self.table(project, drawing, visibility, cx));
        (div().w_full().min_w_0().child(page), properties)
    }

    /// @brief 현재 검사와 직전 검사 기록을 구분하고 실패하면 다음 조치를 표 위에서 안내한다.
    fn table(&self, project: &Project, drawing: &Drawing, visibility: &LayerVisibility, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().w_full().min_w_0().flex().flex_col().gap_2()
            .child(section_title("문제와 위치 이동"));
        let current = self.inspection.current(project.head());
        let mut toolbar = div().flex().flex_wrap().items_center().justify_between().gap_2().child(self.commands(cx));
        if let (Some(position), Some(revision)) = (self.selected, self.inspection.revision())
        {
            let actions = self.actions(position, revision, current, drawing, visibility, cx);
            toolbar = toolbar.child(div().id(format!("problem-actions-{}", self.inspection.selection)).child(actions));
        }
        panel = panel.child(toolbar);
        if let (Some(warning), Some(error)) = (self.inspection.warning(), &self.inspection.failure)
        {
            let text = format!("{warning} · 입력 원문을 확인한 뒤 다시 검사하십시오. {error}");
            panel = panel.child(div().id("problems-check-error").accessibility_id("problems-check-error")
                .role(Role::Alert).aria_label(text.clone()).text_sm().px_2().py_1()
                .bg(rgb(0xfff3d8)).text_color(rgb(0x763d09)).child(text));
            if self.inspection.report.is_none()
            {
                return panel;
            }
        }
        let (Some(report), Some(revision)) = (&self.inspection.report, self.inspection.revision()) else
        {
            return panel.child(label("problems-no-report", "검사한 입력이 없습니다.".to_owned()));
        };
        let rows = self.rows();
        let (status, background) = if self.inspection.failure.is_some()
        {
            (format!("이전 검사 · {} · 개정 {revision}", problem_counts(report)), 0xfff3d8)
        }
        else if current
        {
            (format!("{} 입력 · {} · 개정 {revision}", PURPOSES[self.purpose].2, problem_counts(report)), 0xeaf3ff)
        }
        else
        {
            (format!("이전 검사 개정 {revision} · 현재 편집 개정 {}", project.head()), 0xfff3d8)
        };
        panel = panel.child(div().id("problems-status").accessibility_id("problems-status").role(Role::Status)
            .bg(rgb(background)).text_sm().px_2().py_1()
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
        let count = end.saturating_sub(self.offset);
        let mut list = div().min_w_0().w_full().flex().flex_col()
            .on_key_down(cx.listener(move |workspace, event, window, cx|
            {
                if let Some(view) = &workspace.problems
                {
                    row_navigation::move_focus(&view.row_focus, count, event, window, cx);
                }
            }))
            .child(div().id("problems-columns").accessibility_id("problems-columns").role(Role::Group)
                .aria_label("상태, 대상, 이유, 검사 입력, 행동").px_2().py_1().bg(rgb(0xe8eff7))
                .child(problem_columns(["상태", "대상", "이유", "검사 입력", "행동"])));
        for position in self.offset..end
        {
            let index = position - self.offset;
            let row = &rows[position];
            let input = self.inspection.inputs.get(position).and_then(Option::as_ref).is_some();
            let targets = self.visible_targets(row, drawing, visibility).map(|(id, _)| id);
            let action = Action::resolve(current, input, targets).title();
            let subject = problem_subject(row, report);
            let selected = self.selected == Some(position);
            let title = format!("{} · 대상 {subject} · 검사 개정 {revision} · {action}", diagnostic_title(row));
            let button = named_control_frame(format!("problems-row-{position}"), title.clone(), 32 + index as isize)
                .w_full().rounded_none().border_color(rgb(0xdce4ef)).py_2()
                .when(index % 2 == 0, |button| button.bg(rgb(0xffffff)))
                .when(selected, |button| button.bg(rgb(0xe5f0ff)).aria_label(format!("{title} · 선택됨")))
                .focus(|button| button.border_color(rgb(0x1464ce)))
                .child(problem_columns([severity(row), &subject, message(row), &revision_short[..8], action]));
            let button = self.bind(button, None, cx, move |workspace, jump, window, cx|
            {
                workspace.select_problem(position, jump, window, cx);
            });
            let target = &self.row_focus[index];
            if position + 1 == end
            {
                let fields = div().min_w_0().flex().flex_col().gap_2()
                    .child(button.track_focus(&target.handle())).child(self.footer(current, end, cx));
                list = list.child(target.track_group(fields, |parts| parts.first()));
            }
            else
            {
                list = list.child(target.track(button));
            }
        }
        panel.child(list)
    }

    /// @brief 끝 행과 안내가 함께 들어오면 범위와 조작법까지 보여 주고, 넘치면 행을 우선한다.
    fn footer(&self, current: bool, end: usize, cx: &mut Context<Workspace>) -> Div
    {
        let help = if current
        {
            "↑ ↓ 행 이동 · Home과 End로 처음과 끝 이동 · 클릭 또는 공백 키로 선택 · Enter로 실행"
        }
        else
        {
            "이전 검사입니다. Enter로 현재 편집 개정을 다시 검사하십시오."
        };
        div().min_w_0().flex().flex_wrap().items_center().justify_between().gap_2()
            .child(self.paging(end, cx))
            .child(label("problems-help", help.to_owned()).min_w_0().px_2().py_1().bg(rgb(0xeaf3ff)))
    }

    /// @brief 검사 목적을 바꾸거나 다시 선택하면 검사 버튼으로 돌아간다.
    fn commands(&self, cx: &mut Context<Workspace>) -> Div
    {
        let check = self.bind(control("problems-check", "현재 입력 검사", 28), None, cx, |workspace, _, window, cx|
        {
            workspace.check_problems(window, cx);
        });
        let mut bar = div().flex().flex_wrap().gap_2().child(self.check_focus.track(check));
        for (index, (_, id, title)) in PURPOSES.into_iter().enumerate()
        {
            let choice = crate::workspace::navigation_control(id, title, 29 + index as isize, index == self.purpose);
            let choice = self.bind(choice, None, cx, move |workspace, _, window, cx|
            {
                if let Some(view) = workspace.problems.as_mut()
                {
                    view.set_purpose(index);
                    view.check_focus.focus(window, cx);
                    workspace.error = None;
                    workspace.scroll.set_offset(Default::default());
                    cx.notify();
                }
            });
            bar = bar.child(self.purpose_focus[index].track(choice));
        }
        bar
    }

    /// @brief 페이지를 벗어나는 선택을 해제하고 현재 표시하는 행 범위를 알린다.
    fn paging(&self, end: usize, cx: &mut Context<Workspace>) -> Div
    {
        let total = self.rows().len();
        let mut bar = div().flex().flex_wrap().items_center().gap_2()
            .child(label("problems-page", format!("{}~{end}번 · 총 {total}건", self.offset + 1)));
        let choices = [
            ("problems-prev", "이전 문제", self.offset.checked_sub(PAGE_SIZE)),
            ("problems-next", "다음 문제", (end < total).then_some(end)),
        ];
        for (index, (id, title, offset)) in choices.into_iter().enumerate()
        {
            let Some(offset) = offset else
            {
                continue;
            };
            let button = self.bind(control(id, title, 40 + index as isize), None, cx, move |workspace, _, window, cx|
            {
                if let Some(view) = workspace.problems.as_mut()
                {
                    view.inspection.renew_page();
                    view.offset = offset;
                    view.selected = None;
                    view.check_focus.focus(window, cx);
                    workspace.scroll.set_offset(Default::default());
                    workspace.error = None;
                    cx.notify();
                }
            });
            bar = bar.child(self.page_focus[index].track(button));
        }
        bar
    }

    /// @brief 속성창과 독립적으로 본문에서 선택한 문제의 다음 동작에 초점을 보낸다.
    fn actions(&self, index: usize, revision: Uuid, current: bool, drawing: &Drawing,
        visibility: &LayerVisibility, cx: &mut Context<Workspace>) -> Div
    {
        let mut line = div().flex().flex_wrap().gap_2();
        if !current
        {
            let check = self.bind(control("problems-recheck", "재검사", 42), Some(index), cx, |workspace, _, window, cx|
            {
                workspace.check_problems(window, cx);
            });
            return line.child(self.input_focus.track(check));
        }
        if let Some(input) = self.inspection.inputs.get(index).and_then(Option::as_ref).cloned()
        {
            let id = match input
            {
                ProblemInput::Geometry(_) => "problems-open-geometry-input",
                ProblemInput::Rule(_) => "problems-open-rule-input",
            };
            let button = self.bind(control(id, "입력란으로 이동", 42), Some(index), cx, move |workspace, _, window, cx|
            {
                workspace.open_problem_input(revision, &input, window, cx);
            });
            line = line.child(self.input_focus.track(button));
        }
        let targets = self.visible_targets(&self.rows()[index], drawing, visibility);
        for (order, ((id, title), focus)) in targets.zip(&self.target_focus).enumerate()
        {
            let button = named_control(format!("problems-locate-{id}"), format!("{title} 위치로 이동"), 43 + order as isize);
            let button = self.bind(button, Some(index), cx, move |workspace, _, window, cx|
            {
                workspace.locate_problem(revision, id, window, cx);
            });
            line = line.child(focus.track(button));
        }
        line
    }

    /// @brief 현재 개정과 검사 원본을 구분하고 직접 기록한 한계와 위치만 보여준다.
    fn inspector(&self, project: &Project) -> Div
    {
        let mut panel = div().min_w_0().p_3().flex().flex_col().gap_2().child(section_title("검사 문맥"))
            .child(label("problems-purpose", format!("검사 목적 · {}", PURPOSES[self.purpose].2)))
            .child(label("problems-current-revision", format!("현재 편집 개정 {}", project.head())));
        if let Some(warning) = self.inspection.warning()
        {
            panel = panel.child(label("problems-revision-state", warning.to_owned()).text_color(rgb(0x84450a)));
        }
        let (Some(report), Some(revision)) = (&self.inspection.report, self.inspection.revision()) else
        {
            return panel;
        };
        let kind = if self.inspection.current(project.head())
        {
            "현재 편집과 같은 검사"
        }
        else
        {
            "이전 검사 · 재검사 필요"
        };
        panel = panel.child(label("problems-input-revision", format!("검사 개정 {revision}")))
            .when(self.inspection.failure.is_none(), |panel| panel
                .child(label("problems-revision-state", kind.to_owned()).text_color(rgb(0x1157b3))));
        let Some(row) = self.selected.and_then(|index| self.rows().get(index)) else
        {
            return panel.child(label("problems-selection", "선택한 문제가 없습니다.".to_owned()));
        };
        let fields = row["field_paths"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>();
        panel.child(section_title("선택한 진단").text_sm())
            .child(label("problems-selection", problem_subject(row, report)))
            .child(label("problems-diagnostic", diagnostic_title(row)))
            .when_some(limit_values(row), |panel, values| panel.child(label("problems-limits", values)))
            .when_some(location(row), |panel, [x, y]| panel.child(label("problems-location",
                format!("검사 위치 · X {x:.4} mm · Y {y:.4} mm"))))
            .when(!fields.is_empty(), |panel| panel.child(label("problems-fields", fields.join(" · ")).text_xs()))
    }
}

/// @brief 머리글과 본문에서 상태·검사 입력·행동의 폭을 맞추고 남은 폭은 긴 사유에 배정한다.
fn problem_columns([status, target, reason, revision, action]: [&str; 5]) -> Div
{
    div().w_full().flex().items_start().gap_1().text_sm()
        .child(div().w(relative(0.10)).min_w_0().child(status.to_owned()))
        .child(div().w(relative(0.23)).min_w_0().truncate().child(target.to_owned()))
        .child(div().flex_1().min_w_0().child(reason.to_owned()))
        .child(div().w(relative(0.15)).min_w_0().child(revision.to_owned()))
        .child(div().w(relative(0.16)).min_w_0().child(action.to_owned()))
}
