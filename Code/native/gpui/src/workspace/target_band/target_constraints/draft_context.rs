//! @brief 제약을 수정하는 동안에도 선택한 목표와 저장 개정, 진입한 검사의 원래 근거를 표시한다.

use super::{TargetConstraints, label, number, rows, text};
use gpui::{Div, div, prelude::*, rgb};
use serde_json::Value;

/// @brief 사용자가 입력한 초안이 현재 검사 결과로 보이지 않도록 비교 기준을 구분한다.
pub(super) fn baseline(report: &Value) -> Div
{
    let target = text(&report["target_name"]);
    let id = text(&report["target_id"]);
    let revision = text(&report["revision_id"]);
    div().flex().flex_col().gap_1().w_full().bg(rgb(0xe8f1fb)).p_2()
        .child(label("target-draft-origin", format!("편집 목표 · {target} · {id}")))
        .child(label("target-draft-revision", format!("기준 개정 · {revision}")))
}

/// @brief 수식은 사용자의 원문으로 남기고 수식이 없는 경우에도 평가값의 미정 상태를 유지한다.
pub(super) fn parameter(report: &Value) -> Div
{
    let selected = &report["selection"];
    let quantity = &selected["evaluated"];
    let value = text(&quantity["value"]);
    let display = if value.is_empty()
    {
        "미정".to_owned()
    }
    else
    {
        format!("{value} {}", text(&quantity["unit"]))
    };
    let name = text(&selected["name"]);
    baseline(report)
        .child(label("target-draft-evaluation", format!("{name} · 현재 평가값 {display}")))
        .when_some(selected["expression"].as_str(), |panel, formula|
        {
            panel.child(label("target-draft-expression", format!("표현식 · {formula}")))
        })
}

impl TargetConstraints
{
    /// @brief 이전 개정이나 일반 편집으로 진입하면 검사 수치를 새 제약의 근거로 표시하지 않는다.
    pub(super) fn board_context(&self, from_check: bool) -> Div
    {
        let panel = baseline(&self.report);
        let (true, Some(report), Some(id)) = (from_check, &self.history.report, self.selected_check.as_deref()) else
        {
            return panel;
        };
        if report["revision_id"] != self.report["revision_id"]
        {
            return panel;
        }
        let Some(row) = rows(&report["checks"]).iter().chain(rows(&report["issues"])).find(|row| row["id"] == id) else
        {
            return panel;
        };
        let title = text(&row["details"]["label"]);
        let unit = text(&row["unit"]);
        let measured = number(&row["measured"], unit);
        let limit = number(&row["limit"], unit);
        panel.child(label("target-draft-measured",
            format!("저장된 검사 · {title} · 측정값 {measured} · 한계 {limit}")))
    }
}
