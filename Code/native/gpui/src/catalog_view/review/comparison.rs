//! @brief 기준 개정의 층과 검토 후보를 같은 ID끼리 비교하고 초점에 맞춰 양쪽 열을 함께 표시한다.

use super::{CatalogView, Checks, ProjectReview, diagnostics, layer_text};
use super::diagnostics::Field;
use crate::scroll_target::Target;
use crate::workspace::label;
use gpui::{Context, Div, Role, ScrollHandle, Window, div, prelude::*, px, rgb};
use serde_json::Value;

/// @brief 최초 기준 개정의 이름·역할·두께·재료를 유지한다. 이후의 검토 후보로 덮어쓰지 않는다.
pub(in crate::catalog_view) struct Comparison
{
    before: Vec<(String, String)>,
    rows: Vec<Target>,
    pub(super) fix: Target,
    pub(super) apply: Target,
}

/// @brief 기존의 재료 ID가 없을 때만 미정으로 표기하고 참조 오류를 구분한다.
fn original_layers(context: &Value) -> Vec<(String, String)>
{
    context["layers"].as_array().into_iter().flatten().filter_map(|layer|
    {
        let id = layer["id"].as_str()?;
        let material = if layer["material_id"].is_null()
        {
            "재료 미정"
        }
        else
        {
            context["materials"].as_array().into_iter().flatten()
                .find(|item| item["id"] == layer["material_id"])
                .and_then(|item| item["name"].as_str()).unwrap_or("재료 확인 필요")
        };
        Some((id.to_owned(), format!("{} · {material}", layer_text(layer))))
    }).collect()
}

/// @brief 표시 이름이 같거나 순서가 바뀌어도 후보의 ID가 기준 개정에 없으면 새 층으로 분류한다.
fn previous<'a>(rows: &'a [(String, String)], layer: &Value) -> &'a str
{
    let Some(id) = layer["id"].as_str() else
    {
        return "층 확인 필요";
    };
    rows.iter().find(|row| row.0 == id).map_or("새 층", |row| row.1.as_str())
}

/// @brief 코어가 보존을 확인한 항목만 유지 상태로 표시한다.
fn preserved(changes: &Value) -> String
{
    [("board_preserved", "기판 외곽"), ("geometry_preserved", "패턴"), ("nets_preserved", "네트")]
        .into_iter().map(|(key, name)|
        {
            let status = if changes[key] == true { "유지" } else { "보존 미확인" };
            format!("{name} {status}")
        }).collect::<Vec<_>>().join(" · ")
}

impl Comparison
{
    /// @brief 같은 제조사 표에서 재검토하는 동안 행과 명령의 키보드 위치를 유지한다.
    pub(in crate::catalog_view) fn new(
        context: &Value, candidate: &Value, window: &mut Window, cx: &mut Context<CatalogView>,
    ) -> Self
    {
        let mut target = |order|
        {
            let focus = cx.focus_handle().tab_index(order).tab_stop(true);
            Target::new(focus, window, cx)
        };
        let count = candidate["candidate_layers"].as_array().map_or(0, Vec::len);
        Self {
            before: original_layers(context),
            rows: (0..count).map(|index| target(30 + index as isize)).collect(),
            fix: target(19), apply: target(20),
        }
    }

    /// @brief 추가·유지·제거 행을 구분하고 각 설정에 초점이 오면 기준과 후보를 함께 드러낸다.
    pub(super) fn rows_view(
        &self, review: &ProjectReview, checks: &Checks, show_controls: bool,
        scroll: &ScrollHandle, cx: &mut Context<CatalogView>,
    ) -> Div
    {
        let candidate = &review.candidate;
        let id = review.id;
        let row = || div().grid().grid_cols(2).gap_2().min_w_0().border_t_1().border_color(rgb(0xd0d8e3)).py_1();
        let mut table = div().flex().flex_col().min_w_0()
            .child(label("catalog-changes-preserved", preserved(&candidate["changes"])))
            .child(row().id("catalog-changes-heading").accessibility_id("catalog-changes-heading")
                .role(Role::Group).aria_label("기존 층과 검토 후보").bg(rgb(0xe8eff7))
                .child(label("catalog-base-column", "기존 층".to_owned()))
                .child(label("catalog-review-column", "검토 후보".to_owned())));
        for (index, layer) in candidate["candidate_layers"].as_array().into_iter().flatten().enumerate()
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
            let mut after = div().flex().flex_wrap().min_w_0().items_center().gap_1()
                .child(div().id(("catalog-project-layer", index)).accessibility_id(format!("catalog-project-layer-{index}"))
                    .role(Role::Label).min_w_0()
                    .when(missing || checks.missing(index, Field::Thickness), |line| line.text_color(rgb(0x864600)))
                    .aria_value(text.clone()).child(text));
            let target = self.rows.get(index).filter(|_| show_controls);
            if let Some(target) = target
            {
                let button = div().id(("catalog-edit-layer", index)).accessibility_id(format!("catalog-edit-layer-{index}"))
                    .role(Role::Button).track_focus(&target.focus)
                    .aria_label(format!("{} 층 설정", layer["name"].as_str().unwrap_or("층")))
                    .border_1().border_color(rgb(0x8298aa)).px_2().py_0p5().rounded(px(4.)).cursor_pointer()
                    .focus(|style| style.border_color(rgb(0x125ba3))).child("층 설정")
                    .on_click(cx.listener(move |view, _, window, cx|
                    {
                        if id.current(view)
                        {
                            view.edit_layer(index, window, cx);
                        }
                    }));
                after = after.child(button);
            }
            let prior = previous(&self.before, layer).to_owned();
            let pair = row().child(label(format!("catalog-prior-layer-{index}"), prior).min_w_0()).child(after);
            table = table.child(match target
            {
                Some(target) => target.track(scroll, pair),
                None => pair,
            });
        }
        for (index, removed) in candidate["changes"]["stackup"]["removed"].as_array().into_iter().flatten().enumerate()
        {
            if let Some((_, text)) = self.before.iter().find(|(key, _)| removed.as_str() == Some(key.as_str()))
            {
                table = table.child(row()
                    .child(label(format!("catalog-removed-layer-{index}"), text.clone()).min_w_0())
                    .child(label(format!("catalog-removed-state-{index}"), "제거".to_owned())));
            }
        }
        table
    }
}

#[cfg(test)]
mod tests
{
    use super::{original_layers, preserved, previous};
    use serde_json::json;

    /// @brief 이름이 같은 두 층이 이동하면 ID로 기존 두께와 재료를 찾고 추가 층은 분리한다.
    #[test]
    fn reordered_layers_keep_their_own_baselines()
    {
        let context = json!({
            "layers":[
                {"id":"a","name":"동박","role":"conductor","thickness_mm":0.02,"material_id":"c"},
                {"id":"b","name":"동박","role":"conductor","thickness_mm":null,"material_id":null}
            ],
            "materials":[{"id":"c","name":"기준 동박"}]
        });
        let rows = original_layers(&context);
        assert_eq!(previous(&rows, &json!({"id":"b"})), "동박 · 도체 · 두께 미정 · 재료 미정");
        assert_eq!(previous(&rows, &json!({"id":"a"})), "동박 · 도체 · 0.02 mm · 기준 동박");
        assert_eq!(previous(&rows, &json!({"id":"new","name":"동박"})), "새 층");
        assert_eq!(previous(&rows, &json!({})), "층 확인 필요");
    }

    /// @brief 기판 보존 결과가 패턴과 네트 보존까지 대신하지 않는다.
    #[test]
    fn preservation_needs_an_explicit_result_for_each_item()
    {
        let changes = json!({"board_preserved":true, "geometry_preserved":false});
        assert_eq!(preserved(&changes), "기판 외곽 유지 · 패턴 보존 미확인 · 네트 보존 미확인");
    }
}
