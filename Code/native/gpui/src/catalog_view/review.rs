//! @brief 제조업체 원문, 모델에 반영할 적층과 급전의 검토 결과를 구분한다.

use super::{CatalogView, ProjectReview, label, port_editor, section_title};
use gpui::{Context, Role, SharedString, div, prelude::*, px, rgb};
use serde_json::Value;
use uuid::Uuid;

mod checks;
mod diagnostics;
mod panel;

pub(super) use checks::Checks;
pub(super) use panel::apply_button;
use diagnostics::Field;

/// @brief 코어의 채택 명령은 유지하고, 같은 내용도 재검토가 성공할 때마다 화면에서 구분한다.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ReviewId
{
    pub(super) command: Uuid,
    pass: u64,
}

impl ReviewId
{
    pub(super) fn new() -> Self
    {
        Self { command: Uuid::new_v4(), pass: 0 }
    }

    pub(super) fn advance(&mut self)
    {
        self.pass += 1;
    }

    fn group_id(self) -> String
    {
        format!("catalog-project-review-{}-{}", self.command, self.pass)
    }

    pub(super) fn current(self, view: &CatalogView) -> bool
    {
        view.editor.is_none() && view.decision.is_none()
            && view.review.as_ref().is_some_and(|review| review.id == self)
    }
}

/// @brief 아래에서 위 순서의 층, 미정값과 제조 원문의 검토 이유를 읽기 가능한 항목으로 표시한다.
pub(super) fn draft_panel(draft: &Value) -> gpui::Stateful<gpui::Div>
{
    let mut view = div().id("catalog-draft").accessibility_id("catalog-draft").role(Role::Group)
        .aria_label("원문 적층 초안").flex().flex_col().gap_1().border_1().rounded(px(4.))
        .border_color(rgb(0xd0d8e3)).bg(rgb(0xffffff)).p_2()
        .child(section_title("원문 적층 초안"));
    if let Some(nominal) = draft["nominal_thickness_mm"].as_f64()
    {
        view = view.child(label("catalog-draft-nominal",format!("원문 공칭 두께 {nominal} mm")));
    }
    if let Some(layers) = draft["layers"].as_array().filter(|layers| !layers.is_empty())
    {
        view = view.child(label("catalog-draft-order", "아래에서 위 순서".to_owned()));
        for (index, layer) in layers.iter().enumerate()
        {
            let text = layer_text(layer);
            view = view.child(div().id(("catalog-draft-layer",index)).accessibility_id(format!("catalog-draft-layer-{index}"))
                .role(Role::Label).aria_value(text.clone()).child(text));
        }
    }
    if let Some(issues) = draft["issues"].as_array()
    {
        for (index, issue) in issues.iter().enumerate()
        {
            if let Some(message) = issue["message"].as_str()
            {
                let text: SharedString = crate::core_display::message(message).to_owned().into();
                view = view.child(div().id(("catalog-draft-issue",index)).accessibility_id(format!("catalog-draft-issue-{index}"))
                    .role(Role::Label).aria_value(text.clone()).child(text));
            }
        }
    }
    view
}

/// @brief 두께가 없는 원문과 후보에는 수치나 단위를 붙이지 않는다.
pub(super) fn millimeters(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "미정".to_owned(), |mm| format!("{mm} mm"))
}

/// @brief 완성 두께의 공차와 각 층 모델 합계는 독립적인 값으로 남긴다.
fn thickness_summary(candidate: &Value) -> String
{
    let nominal = millimeters(&candidate["source_draft"]["nominal_thickness_mm"]);
    let modeled = millimeters(&candidate["modeled_total_thickness_mm"]);
    format!("원문 공칭 {nominal} · 모델 합계 {modeled}")
}

/// @brief 채택 가능 여부는 코어의 판정을 따르고 경고 수와 차단 수는 별도로 표시한다.
fn review_status(candidate: &Value) -> String
{
    let count = |level: &str| candidate["issues"].as_array().into_iter().flatten()
        .filter(|issue| issue["severity"] == level).count();
    let status = if candidate["can_apply"] == true
    {
        "채택 가능"
    }
    else
    {
        "채택 보류"
    };
    format!("{status} · 차단 {}건 · 경고 {}건", count("blocker"), count("warning"))
}

/// @brief 검토 직후 도체와 재료 대응, 채택을 막는 문제를 같은 후보에 표시한다.
pub(super) fn project_panel(
    review: &ProjectReview, checks: &Checks, show_controls: bool,
    scroll: &gpui::ScrollHandle, cx: &mut Context<CatalogView>,
) -> gpui::Stateful<gpui::Div>
{
    let candidate = &review.candidate;
    let changes = &candidate["changes"]["stackup"];
    let count = |key: &str| changes[key].as_array().map_or(0,Vec::len);
    let additions = count("added");
    let removals = count("removed");
    let changed = count("changed");
    let id = review.id;
    let mut view = div().id(id.group_id())
        .accessibility_id("catalog-project-review").role(Role::Group)
        .aria_label("프로젝트 적층 후보").flex().flex_col().gap_1().border_1().rounded(px(4.))
        .border_color(rgb(0xd0d8e3)).bg(rgb(0xffffff)).p_2()
        .child(panel::summary(review, checks, show_controls, cx))
        .child(label("catalog-review-thickness", thickness_summary(candidate)))
        .child(label("catalog-project-changes",format!("추가 {additions}층 · 제거 {removals}층 · 수정 {changed}층")));
    if !review.ports.is_empty()
    {
        let updates = review.input.pointer("/specification/port_updates");
        view = view.child(port_editor::port_list(&review.ports, updates, id, show_controls, scroll, cx));
    }
    if let Some(layers) = candidate["candidate_layers"].as_array()
    {
        for (index,layer) in layers.iter().enumerate()
        {
            let missing = checks.needs_material(index);
            let mut text = layer_text(layer);
            if missing
            {
                text = format!("{text} · 재료 미정").into();
            }
            else if let Some(name) = diagnostics::material_name(candidate, layer)
            {
                text = format!("{text} · {name}").into();
            }
            let row = div().flex().flex_wrap().items_center().gap_2().child(div().id(("catalog-project-layer",index))
                .accessibility_id(format!("catalog-project-layer-{index}")).role(Role::Label)
                .when(missing || checks.missing(index, Field::Thickness), |line| line.text_color(rgb(0x864600)))
                .aria_value(text.clone()).child(text))
                .when(show_controls, |row| row.child(div().id(("catalog-edit-layer",index))
                    .accessibility_id(format!("catalog-edit-layer-{index}")).role(Role::Button).tab_index(30+index as isize)
                    .aria_label(format!("{} 층 설정",layer["name"].as_str().unwrap_or("층")))
                    .border_1().border_color(rgb(0x8298aa)).px_2().py_0p5().rounded(px(4.)).cursor_pointer()
                    .focus(|style| style.border_color(rgb(0x125ba3))).child("층 설정")
                    .on_click(cx.listener(move |view, _, window, cx|
                    {
                        if id.current(view)
                        {
                            view.edit_layer(index, window, cx);
                        }
                    }))));
            view = view.child(row);
        }
    }
    if !checks.details.is_empty() || !checks.remaining.is_empty()
    {
        view = view.child(panel::details(checks));
    }
    if let Some(issues) = candidate["issues"].as_array()
    {
        for (index,issue) in issues.iter().enumerate()
        {
            if let Some(message) = issue["message"].as_str()
            {
                let text: SharedString = port_editor::issue_text(&review.ports, issue)
                    .unwrap_or_else(|| crate::core_display::message(message).to_owned()).into();
                view = view.child(div().id(("catalog-project-issue",index)).accessibility_id(format!("catalog-project-issue-{index}"))
                    .role(Role::Label).aria_value(text.clone()).child(text));
            }
        }
    }
    view
}

/// @brief 원문과 검토 행, 층 설정 제목에서 같은 층 역할을 표시한다.
pub(super) fn layer_role(layer: &Value) -> &'static str
{
    match layer["role"].as_str()
    {
        Some("conductor") => "도체",
        Some("dielectric") => "유전체",
        Some("coating") => "피복",
        Some("adhesive") => "접착층",
        Some("air") => "공기",
        _ => "역할 미정",
    }
}

/// @brief 원문과 후보의 미정 두께를 수치 0과 구분한다.
fn layer_text(layer: &Value) -> SharedString
{
    let name = layer["name"].as_str().unwrap_or("");
    let role = layer_role(layer);
    let thickness = layer["thickness_mm"].as_f64().map_or_else(|| "두께 미정".to_owned(), |value| format!("{value} mm"));
    format!("{name} · {role} · {thickness}").into()
}

#[cfg(test)]
mod tests
{
    use super::{ReviewId, review_status, thickness_summary};
    use serde_json::json;

    /// @brief 같은 검토 내용도 다시 계산하면 지난 단추만 만료하고 채택 명령은 유지한다.
    #[test]
    fn repeated_review_expires_the_control_group_but_keeps_the_command()
    {
        let first = ReviewId::new();
        let mut current = first;
        current.advance();
        assert!(first != current);
        assert_ne!(first.group_id(), current.group_id());
        assert_eq!(first.command, current.command);
        assert_ne!(first.group_id(), ReviewId::new().group_id());
    }

    /// @brief 미정 두께에는 공칭값을 대신 쓰지 않으며 차단과 경고를 합치지 않는다.
    #[test]
    fn review_preserves_unknowns_and_uses_core_decision()
    {
        let mut candidate = json!({
            "source_draft": {"nominal_thickness_mm": 0.6},
            "issues": [{"severity": "blocker"}, {"severity": "warning"}],
            "can_apply": false
        });
        assert_eq!(thickness_summary(&candidate), "원문 공칭 0.6 mm · 모델 합계 미정");
        assert_eq!(review_status(&candidate), "채택 보류 · 차단 1건 · 경고 1건");
        candidate["issues"] = json!([{"severity": "warning"}]);
        candidate["modeled_total_thickness_mm"] = json!(0.6358);
        assert_eq!(review_status(&candidate), "채택 보류 · 차단 0건 · 경고 1건");
        candidate["can_apply"] = json!(true);
        assert_eq!(review_status(&candidate), "채택 가능 · 차단 0건 · 경고 1건");
        assert_eq!(thickness_summary(&candidate), "원문 공칭 0.6 mm · 모델 합계 0.6358 mm");
    }
}
