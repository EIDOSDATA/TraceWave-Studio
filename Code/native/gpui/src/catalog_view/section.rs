//! @brief 검토 후보의 실제 층 순서와 원문 두께, 급전 편집의 기준 기판을 나란히 표시한다.

use super::{CatalogView, ReviewEditor, label, review::Checks};
use gpui::{Div, Role, div, prelude::*, px, rgb};
use serde_json::Value;

/// @brief 두께가 없는 층도 같은 높이의 행으로 남기고 위쪽 도체부터 읽는다.
fn schematic(
    layers: &[Value], selected: Option<usize>, occupied: Option<usize>, total: Option<f64>, checks: Option<&Checks>,
) -> Div
{
    let mut panel = div().id("catalog-section").accessibility_id("catalog-section")
        .role(Role::Group).aria_label("위에서 아래 순서의 층 구성 · 두께 비례 아님")
        .flex().flex_col().gap_1().min_w_0()
        .child(label("catalog-section-caption", "층 구성 · 두께 비례 아님".into()));
    for (index, layer) in layers.iter().enumerate().rev()
    {
        let name = layer["name"].as_str().unwrap_or("이름 미정");
        let (role, fill) = match layer["role"].as_str()
        {
            Some("conductor") => ("도체", 0xffe3c4),
            Some("dielectric") => ("유전체", 0xdfeee6),
            _ => ("기타", 0xe8eff7),
        };
        let thickness = layer["thickness_mm"].as_f64()
            .map_or_else(|| "미정".to_owned(), |mm| format!("{mm} mm"));
        let active = selected == Some(index);
        let in_use = occupied == Some(index);
        let missing = checks.is_some_and(|report| report.needs_material(index));
        let mut caption = if active
        {
            format!("▶ {name}")
        }
        else if in_use
        {
            format!("! {name} · 연결됨")
        }
        else
        {
            name.to_owned()
        };
        if missing
        {
            caption.push_str(" · 재료 미정");
        }
        let id = format!("catalog-section-{index}");
        panel = panel.child(div().id(id.clone()).accessibility_id(id).role(Role::Label)
            .aria_value(format!("{caption} · {role} · {thickness}"))
            .flex().items_center().justify_between().px_1().gap_1().text_size(px(12.))
            .bg(rgb(fill)).border_1().border_color(rgb(fill))
            .when(missing, |row| row.text_color(rgb(0x703900)))
            .when(active, |row| row.border_color(rgb(0x1464ce)))
            .when(in_use, |row| row.border_color(rgb(0xb43a32)).text_color(rgb(0x952219)))
            .child(div().min_w_0().child(caption))
            .child(div().flex_none().child(thickness)));
    }
    if let Some(sum) = total
    {
        panel = panel.child(label("catalog-section-total", format!("모델 합계 {sum} mm")));
    }
    div().child(panel)
}

impl CatalogView
{
    /// @brief 원문 초안과 검토한 후보를 구별하고 급전 편집 중에는 기준 개정만 그린다.
    pub(super) fn reference_panel(&self, checks: Option<&Checks>) -> Option<Div>
    {
        if let Some(ReviewEditor::Port(editor)) = &self.editor
        {
            if let Some(scene) = &editor.reference
            {
                let drawing = crate::board_scene::comparison_drawing_named(
                    scene, scene, true, "catalog-port-board",
                );
                return Some(div().flex().flex_col().gap_1()
                    .child(label("catalog-port-reference", "기준 기판 · 입력 반영 전".into()))
                    .child(drawing));
            }
        }
        let draft = self.draft.as_ref()?;
        let (selected, occupied) = if let Some(ReviewEditor::Layer(editor)) = &self.editor
        {
            let selected = draft["layers"].as_array()?.iter().position(|layer| layer["key"] == editor.key);
            (selected, editor.occupied_row())
        }
        else
        {
            (None, None)
        };
        let (layers, total) = if let Some(review) = &self.review
        {
            (&review.candidate["candidate_layers"], review.candidate["modeled_total_thickness_mm"].as_f64())
        }
        else
        {
            (&draft["layers"], None)
        };
        let layers = layers.as_array().filter(|layers| !layers.is_empty())?;
        Some(schematic(layers, selected, occupied, total, checks))
    }
}
