//! @brief 선택한 매개변수의 검사 판정과 편집 경로를 저장 개정에 연결한다.

use super::{Workspace, label, rows, section_title, text, uuid};
use super::check::{number, result_status};
use super::parameters::ParameterConstraints;
use gpui::{Context, Div, Role, div, prelude::*, px, rgb};
use serde_json::Value;
use std::collections::BTreeSet;
use uuid::Uuid;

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

fn checks(report: &Value, parameter: Uuid) -> Vec<(ParameterField, &Value)>
{
    let parameter = parameter.to_string();
    [ParameterField::Minimum, ParameterField::Maximum, ParameterField::Integer].into_iter().filter_map(|field| {
        let (name, _) = field.name();
        let row = rows(&report["checks"]).iter().chain(rows(&report["issues"])).find(|row|
            row["rule"] == name && rows(&row["object_ids"]).iter().any(|id| id == &parameter))?;
        Some((field, row))
    }).collect()
}

impl ParameterConstraints
{
    pub(super) fn render_parameter_check(&self, report: &Value, saved: &Value, pending: Option<Uuid>, history: Div,
        cx: &mut Context<Workspace>) -> Div
    {
        let Some(parameter) = self.selected_parameter() else
        {
            return div();
        };
        let current = &report["revision_id"] == saved;
        let checks = checks(report, parameter);
        let issues = checks.iter().filter(|(_, row)| row["status"] == "failed" || row["status"] == "not_evaluated");
        let paths = issues.clone().flat_map(|(_, row)| rows(&row["field_paths"])).filter_map(Value::as_str).collect::<BTreeSet<_>>();
        let fixes = div().flex().flex_wrap().gap_2().children(issues.filter_map(|(field, row)| {
            if !current || pending.is_some() || row["status"] != "failed"
            {
                return None;
            }
            let field = *field;
            let (key, title) = field.name();
            Some(crate::workspace::named_control(format!("target-parameter-issue-{key}"), format!("{title} 편집"), 141)
                .on_click(cx.listener(move |view, _, window, cx| view.begin_target_parameter_constraint_at(Some(field), window, cx))))
        }));
        let cards = div().flex().flex_wrap().gap_2().children(checks.iter().map(|(field, row)| {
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
        let conductors_revision = (current && pending.is_none() && !paths.is_empty()).then(|| uuid(saved)).flatten();
        let revision_label = if current { "검사 개정" } else { "이전 검사 개정" };
        div().child(div().id("target-parameter-check-result").accessibility_id("target-parameter-check-result")
            .role(Role::Group).aria_label("선택 매개변수의 제약 검사").track_focus(&self.check_focus)
            .w_full().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
            .focus(|panel| panel.border_color(rgb(0x125ca5)))
            .child(section_title("매개변수 제약 검사 결과"))
            .child(label("target-parameter-check-revision", format!("{revision_label} {}", text(&report["revision_id"]))))
            .when(!current, |panel| panel.child(label("target-parameter-check-stale",
                "현재 저장 개정의 검사 결과가 필요하면 다시 검사하십시오.".to_owned())))
            .child(history)
            .when(report["checks_truncated"] == true || report["issues_truncated"] == true, |panel| panel.child(
                label("target-parameter-check-truncated", "응답 크기 상한으로 전체 검사 행 일부가 생략됐습니다.".to_owned())))
            .when(checks.is_empty(), |panel| panel.child(label("target-parameter-check-empty",
                "선택한 매개변수의 검사 행이 없습니다.".to_owned())))
            .child(cards)
            .when(!paths.is_empty(), |panel| panel.child(section_title("문제 경로"))
                .children(paths.into_iter().enumerate().map(|(index, path)| label(format!("target-parameter-check-path-{index}"), path.to_owned()))))
            .child(fixes)
            .when_some(conductors_revision, |panel, revision| {
                panel.child(self.conductors.render(self.conductor_items(), revision, cx))
            }))
    }
}
