//! @brief 기판 한계 검사에서 저장 개정, 비교 수치와 문제 경로를 표시한다.

use super::{BOARD_LIMITS, CheckHistory, TargetConstraints, Workspace, control, label, rows, section_title, text, uuid};
use crate::workspace::named_control_frame;
use gpui::{Context, Div, Role, Window, div, prelude::*, px, rgb};
use serde_json::Value;

mod input;

pub(super) fn result_status(status: &Value) -> &'static str
{
    match status.as_str()
    {
        Some("failed") => "위반",
        Some("passed") => "만족",
        Some("not_applicable") => "적용 안 함",
        _ => "미평가",
    }
}

pub(in crate::workspace::target_band) fn number(value: &Value, unit: &str) -> String
{
    let Some(number) = value.as_f64() else
    {
        return "미정".to_owned();
    };
    let decimals = format!("{number:.9}");
    let shown = decimals.trim_end_matches('0').trim_end_matches('.');
    match shown.parse::<f64>()
    {
        Ok(rounded) if rounded == number => format!("{shown} {unit}"),
        Ok(rounded) if rounded != 0.0 => format!("≈{shown} {unit}"),
        _ => format!("{number} {unit}"),
    }
}

fn board_rows(report: &Value) -> impl Iterator<Item = &Value>
{
    BOARD_LIMITS.into_iter().filter_map(|key| {
        rows(&report["checks"]).iter().chain(rows(&report["issues"])).find(|row| row["rule"] == key)
    })
}

/// @brief 일부 항목이 생략된 검사도 화면에 표시된 한계 순서로 초점 위치를 찾는다.
fn selected_position(report: &Value, selected: &str) -> Option<usize>
{
    board_rows(report).position(|row| row["id"].as_str() == Some(selected))
}

impl TargetConstraints
{
    /// @brief 개정이 바뀌면 첫 위반 또는 첫 검사 행으로 선택을 옮긴다.
    pub(super) fn select_first_check(&mut self)
    {
        self.selected_check = self.history.report.as_ref().and_then(|report|
        {
            board_rows(report).find(|row| row["status"] == "failed").or_else(|| board_rows(report).next())
                .and_then(|row| row["id"].as_str()).map(str::to_owned)
        });
    }

    /// @brief 폭이 좁아져도 항목명과 판정은 서로 다른 줄에 두고 선택 여부를 글자로 알린다.
    pub(super) fn render_check(&self, clean: bool, cx: &mut Context<Workspace>) -> Div
    {
        let Some(report) = &self.history.report else
        {
            return div();
        };
        let revision = &report["revision_id"];
        let earlier = revision != &self.report["revision_id"];
        let mut selected = None;
        let table = div().id("target-rule-checks").accessibility_id("target-rule-checks").role(Role::Group)
            .aria_label("기판 한계 검사 결과").flex().flex_wrap().gap_2()
            .children(board_rows(report).enumerate().filter_map(|(index, row)|
            {
                let id = row["id"].as_str()?.to_owned();
                let title = text(&row["details"]["label"]);
                let active = self.selected_check.as_deref() == Some(id.as_str());
                if active
                {
                    selected = Some(row);
                }
                let status = result_status(&row["status"]);
                let unit = text(&row["unit"]);
                let summary = if active
                {
                    format!("선택됨 · {status}")
                }
                else
                {
                    status.to_owned()
                };
                let color = match row["status"].as_str()
                {
                    Some("failed") => 0x942b1b,
                    Some("passed") => 0x176343,
                    _ => 0x425970,
                };
                let focus = &self.check_focus[index];
                let card = div().flex_1().min_w(px(210.)).flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
                    .child(named_control_frame(format!("target-rule-check-row-{}", text(&row["rule"])),
                        format!("{title} · {status}"), 140 + index as isize)
                        .flex().flex_col().gap_1()
                        .child(title.to_owned())
                        .child(div().text_sm().text_color(rgb(color)).child(summary))
                        .track_focus(&focus.handle())
                        .when(active, |action| action.aria_label(format!("선택됨 · {title} · {status}")).bg(rgb(0xdceaf8)))
                        .on_click(cx.listener(move |view, _, _, cx| view.select_target_constraint_check_row(&id, cx))))
                    .child(label(format!("target-rule-check-values-{}", text(&row["rule"])),
                        format!("측정값 {} · 한계 {}", number(&row["measured"], unit), number(&row["limit"], unit))));
                Some(focus.track_group(card, |parts| parts.first()))
            }));
        let counts = &report["counts"];
        let old = if earlier { "이전 검사 개정" } else { "검사 개정" };
        div().w_full().flex().flex_col().gap_2()
            .child(section_title("기판 한계 검사 결과"))
            .child(label("target-rule-check-revision", format!("{old} {}", text(revision))))
            .child(label("target-rule-check-counts", format!("검사 범위 전체 · 위반 {} · 미평가 {}", counts["failed"], counts["not_evaluated"])))
            .child(self.render_check_history(cx))
            .when(earlier, |panel| panel.child(label("target-rule-check-stale", "현재 저장 개정의 검사 결과가 필요하면 다시 검사하십시오.".to_owned())))
            .when(report["checks_truncated"] == true || report["issues_truncated"] == true, |panel| {
                panel.child(label("target-rule-check-truncated", "응답 크기 상한으로 전체 검사 행 일부가 생략됐습니다.".to_owned()))
            })
            .when(board_rows(report).next().is_none(), |panel| panel.child(label("target-rule-check-empty",
                "이 목표에 검사할 기판 한계가 없습니다.".to_owned())))
            .child(table)
            .when_some(selected, |panel, row| {
                panel.child(div().id("target-rule-check-detail").accessibility_id("target-rule-check-detail")
                    .role(Role::Group).aria_label("선택한 검사와 문제 경로").flex().flex_col().gap_1()
                    .when(clean && !earlier, |panel| panel.children(self.input_button(cx)))
                    .child(label("target-rule-check-message", crate::core_display::message(text(&row["message"])).to_owned()))
                    .children(rows(&row["field_paths"]).iter().enumerate().filter_map(|(index, path)| {
                        Some(label(format!("target-rule-check-path-{index}"), path.as_str()?.to_owned()))
                    })))
            })
    }

    /// @brief 원문 검증에 실패해도 경고와 탐색 버튼은 유지한다.
    pub(super) fn render_check_history(&self, cx: &mut Context<Workspace>) -> Div
    {
        let (position, count) = self.history.position();
        let prior = self.history.report_id().unwrap_or_default().to_owned();
        let next = prior.clone();
        div().flex().flex_wrap().gap_2()
            .when_some(self.history.warning.as_ref(), |panel, warning|
            {
                panel.child(label("target-rule-check-warning", warning.clone()).role(Role::Alert)
                    .aria_label(warning.clone()).text_color(rgb(0x942b1b)))
            })
            .when(count > 0, |panel|
            {
                panel.child(label("target-rule-check-position", format!("저장된 검사 {}번 · 총 {count}건", position + 1)))
            })
            .when(position > 0, |panel| panel.child(self.previous_check_focus.track(
                control("target-rule-check-previous", "이전 검사", 68)
                    .on_click(cx.listener(move |view, _, window, cx|
                    {
                        view.select_target_constraint_check(&prior, position - 1, window, cx);
                    })))))
            .when(position + 1 < count, |panel| panel.child(self.next_check_focus.track(
                control("target-rule-check-next", "다음 검사", 69)
                    .on_click(cx.listener(move |view, _, window, cx|
                    {
                        view.select_target_constraint_check(&next, position + 1, window, cx);
                    })))))
    }
}

impl Workspace
{
    pub(super) fn run_target_constraint_check(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            if let Some(rules) = &mut band.constraints
            {
                if let (Some(revision), Some(target)) = (uuid(&rules.report["revision_id"]), uuid(&rules.report["target_id"]))
                {
                    if band.pending.is_some() || rules.parameters.as_ref().is_some_and(|parameters| parameters.has_draft())
                    {
                        return;
                    }
                    match self.project.desktop_check_saved_target_constraints(revision, target)
                    {
                        Ok(_) =>
                        {
                            rules.history = CheckHistory::open(&self.project, target);
                            rules.select_first_check();
                            if let Some(parameters) = &mut rules.parameters
                            {
                                parameters.conductors.reset();
                                if rules.history.report.is_some()
                                {
                                    parameters.check_focus.focus(window, cx);
                                }
                            }
                            else if let (Some(report), Some(selected)) = (&rules.history.report, &rules.selected_check)
                                && let Some(index) = selected_position(report, selected)
                            {
                                rules.check_focus[index].focus_after_layout(&self.scroll, window, cx);
                            }
                            rules.error = None;
                            if rules.parameters.is_none() || window.viewport_size().width >= px(super::parameters::PAIRED_WIDTH)
                            {
                                self.scroll.set_offset(Default::default());
                            }
                        }
                        Err(error) => rules.error = Some(error.to_string()),
                    }
                    cx.notify();
                }
            }
        }
    }

    fn select_target_constraint_check(&mut self, source: &str, position: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            if let Some(rules) = &mut band.constraints
            {
                let (_, count) = rules.history.position();
                if rules.draft.is_none() && !rules.parameters.as_ref().is_some_and(|parameters| parameters.has_draft())
                    && rules.history.move_from(&self.project, source, position)
                {
                    rules.select_first_check();
                    if let Some(parameters) = &mut rules.parameters
                    {
                        parameters.conductors.reset();
                    }
                    if position == 0
                    {
                        rules.next_check_focus.focus(window, cx);
                    }
                    else if position + 1 == count
                    {
                        rules.previous_check_focus.focus(window, cx);
                    }
                    cx.notify();
                }
            }
        }
    }

    fn select_target_constraint_check_row(&mut self, row: &str, cx: &mut Context<Self>)
    {
        if let Some(rules) = self.target_band.as_mut().and_then(|band| band.constraints.as_mut())
            && let Some(report) = &rules.history.report
            && let Some(index) = selected_position(report, row)
        {
            // 선택 문구의 줄 수가 달라져도 판정과 한계 수치가 함께 보이게 한다.
            rules.check_focus[index].reveal_after_layout(&self.scroll);
            rules.selected_check = Some(row.to_owned());
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests
{
    use super::selected_position;
    use serde_json::json;

    /// @brief 첫 위반이 X 이외에 있거나 앞선 항목이 빠져도 검사 카드와 초점이 어긋나지 않는다.
    #[test]
    fn board_check_focus_follows_visible_cards_including_issues()
    {
        let report = json!({
            "checks": [
                {"rule": "board_containment", "id": "outside"},
                {"rule": "board_thickness_max", "id": "depth"},
                {"rule": "board_width_max", "id": "x"}
            ],
            "issues": [{"rule": "board_height_max", "id": "y", "status": "failed"}]
        });
        assert_eq!(selected_position(&report, "x"), Some(0));
        assert_eq!(selected_position(&report, "y"), Some(1));
        assert_eq!(selected_position(&report, "depth"), Some(2));
        assert_eq!(selected_position(&report, "outside"), None);
        assert_eq!(selected_position(&report, "old"), None);
    }
}
