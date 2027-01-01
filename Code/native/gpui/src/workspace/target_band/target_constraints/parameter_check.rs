//! @brief 선택한 매개변수의 검사 판정과 편집 경로를 저장 개정에 연결한다.

use super::{Workspace, label, rows, section_title, text, uuid};
use super::check::{number, result_status};
use super::parameters::ParameterConstraints;
use gpui::{Context, Div, Role, div, prelude::*, px, rgb};
use serde_json::Value;
use std::collections::BTreeSet;
use uuid::Uuid;

mod selection;
pub(super) use selection::Selection;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub(in crate::workspace::target_band) enum ParameterField
{
    Minimum,
    Maximum,
    Integer,
}

impl ParameterField
{
    fn name(self) -> (&'static str, &'static str)
    {
        match self
        {
            Self::Minimum => ("parameter_minimum", "하한"),
            Self::Maximum => ("parameter_maximum", "상한"),
            Self::Integer => ("parameter_integer", "정수 제약"),
        }
    }
}

impl Workspace
{
    /// @brief 표시 이후 목표·검사·변수 또는 편집 상태가 바뀐 클릭은 새 입력에 전달하지 않는다.
    pub(super) fn accepts_parameter_action(&self, action: Selection) -> bool
    {
        let Some(band) = &self.target_band else
        {
            return false;
        };
        let Some(rules) = &band.constraints else
        {
            return false;
        };
        let (Some(parameters), Some(report)) = (&rules.parameters, &rules.history.report) else
        {
            return false;
        };
        !parameters.has_draft() && band.selected() == Some(action.target)
            && self.project.head() == action.revision && self.project.saved_revision() == action.revision
            && action.actionable(&parameters.report, band.pending)
            && Selection::read(&parameters.report, report) == Some(action)
    }
}

impl ParameterConstraints
{
    /// @brief 과거 한계와 현재 입력을 분리하고 현재 검사에 한해서만 관련 도체와 위반 입력을 연결한다.
    pub(super) fn render_parameter_check(&self, report: &Value, pending: Option<Uuid>, history: Div,
        cx: &mut Context<Workspace>) -> Div
    {
        let Some(selection) = Selection::read(&self.report, report) else
        {
            return div().child(history).child(label("target-parameter-no-selection",
                "검사 결과를 대조할 현재 매개변수가 없습니다.".to_owned()));
        };
        let current = uuid(&self.report["revision_id"]) == Some(selection.revision);
        let actionable = selection.actionable(&self.report, pending);
        let checks = selection.checks(report);
        let issues = checks.iter().filter(|(_, row)| row["status"] == "failed" || row["status"] == "not_evaluated");
        let paths = issues.clone().flat_map(|(_, row)| rows(&row["field_paths"])).filter_map(Value::as_str).collect::<BTreeSet<_>>();
        let fixes = div().flex().flex_wrap().gap_2().children(issues.filter_map(|(field, row)|
        {
            if !actionable || row["status"] != "failed"
            {
                return None;
            }
            let field = *field;
            let (key, title) = field.name();
            let position = match field
            {
                ParameterField::Minimum => 0,
                ParameterField::Maximum => 1,
                ParameterField::Integer => 2,
            };
            let target = &self.corrections[position];
            let button = crate::workspace::named_control(format!("target-parameter-issue-{key}"),
                format!("{title} 편집"), 141 + position as isize)
                .track_focus(&target.focus)
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    if view.accepts_parameter_action(selection)
                    {
                        view.begin_target_parameter_constraint_at(Some(field), window, cx);
                    }
                }));
            Some(target.track(&self.scroll, button))
        }));
        let cards = div().flex().flex_wrap().gap_2().children(checks.iter().map(|(field, row)|
        {
            let (key, title) = field.name();
            let unit = text(&row["unit"]);
            let unit = if unit == "1" { "" } else { unit };
            let measured = number(&row["measured"], unit);
            let limit = number(&row["limit"], unit);
            let comparison = if matches!(field, ParameterField::Integer)
            {
                format!("평가값 {}", measured.trim_end())
            }
            else
            {
                format!("평가값 {} · 한계 {}", measured.trim_end(), limit.trim_end())
            };
            div().id(format!("target-parameter-check-{key}")).accessibility_id(format!("target-parameter-check-{key}"))
                .role(Role::Group).aria_label(title).flex_1().min_w(px(220.)).flex().flex_col().gap_1()
                .p_2().border_1().border_color(rgb(0xd0d8e3))
                .child(label(format!("target-parameter-check-{key}-status"), format!("{title} · {}", result_status(&row["status"]))))
                .child(label(format!("target-parameter-check-{key}-values"), comparison))
                .child(label(format!("target-parameter-check-{key}-message"), text(&row["message"]).to_owned()))
        }));
        let can_locate = actionable && !paths.is_empty();
        let revision_label = if current { "검사 개정" } else { "이전 검사 개정" };
        div().child(div().id("target-parameter-check-result").accessibility_id("target-parameter-check-result")
            .role(Role::Group).aria_label("선택 매개변수의 제약 검사").track_focus(&self.check_focus)
            .anchor_scroll(Some(self.check_anchor.clone()))
            .w_full().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
            .focus(|panel| panel.border_color(rgb(0x125ca5)))
            .child(section_title("매개변수 제약 검사 결과"))
            .child(history)
            .child(label("target-parameter-check-revision", format!("{revision_label} {}", text(&report["revision_id"]))))
            .when(!current, |panel| panel.child(label("target-parameter-check-stale",
                "현재 저장 개정의 검사 결과가 필요하면 다시 검사하십시오.".to_owned())))
            .when(report["checks_truncated"] == true || report["issues_truncated"] == true, |panel| panel.child(
                label("target-parameter-check-truncated", "응답 크기 상한으로 전체 검사 행 일부가 생략됐습니다.".to_owned())))
            .when(checks.is_empty(), |panel| panel.child(label("target-parameter-check-empty",
                "선택한 매개변수의 검사 행이 없습니다.".to_owned())))
            .child(cards)
            .child(fixes)
            .when(can_locate, |panel|
            {
                panel.child(self.conductors.render(self.conductor_items(), selection, cx))
            })
            .when(!paths.is_empty(), |panel| panel.child(section_title("문제 경로"))
                .children(paths.into_iter().enumerate().map(|(index, path)| label(format!("target-parameter-check-path-{index}"), path.to_owned())))))
    }
}
