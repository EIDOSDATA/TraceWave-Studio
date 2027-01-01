//! @brief 층 편집의 입력 순서와 중복 연결 안내를 스크롤 영역 안에서 유지한다.

use super::{CatalogView, LayerInput};
use crate::catalog_view::review::{layer_role, millimeters};
use crate::catalog_view::{Destination, label, section_title};
use gpui::{Context, Div, Role, ScrollHandle, div, prelude::*, px, rems, rgb};
use serde_json::Value;

/// @brief 편집 중인 값이 직전 검토를 덮어쓴 것처럼 보이지 않도록 두 기준을 분리한다.
pub(super) fn heading(name: &str, source: &Value, reviewed: &Value) -> String
{
    let role = layer_role(source);
    let original = millimeters(&source["thickness_mm"]);
    let prior = millimeters(&reviewed["thickness_mm"]);
    format!("{name} · 층 설정 · {role} · 원문 {original} · 직전 검토 {prior}")
}

impl LayerInput
{
    /// @brief 입력값을 편집할 때는 직전 후보의 단면과 검토 전 입력을 구분한다.
    pub(in crate::catalog_view) fn panel(&self, scroll: &ScrollHandle, inline: bool, cx: &mut Context<CatalogView>) -> impl IntoElement
    {
        let fields = div().grid().grid_cols(2).gap_3()
            .child(self.thickness_target.track(scroll, self.thickness.clone()))
            .child(self.reason_target.track(scroll, self.reason.clone()));
        let mut panel = div().id(("catalog-layer-input", self.thickness.entity_id())).accessibility_id("catalog-layer-input")
            .role(Role::Group).aria_label("층 설정").flex().flex_col().gap_2().min_w_0()
            .child(div().flex().items_center().gap_2().flex_wrap()
                .child(label("catalog-layer-input-name", self.heading.clone()))
                .child(label("catalog-thickness-help", "두 칸을 비우면 원문을 따릅니다. 근거만 입력하면 두께는 미정입니다.".into())
                    .text_size(rems(13. / 16.)).text_color(rgb(0x40556c))))
            .child(fields);
        let group = |heading, buttons: Div|
        {
            div().flex().gap_1().min_w_0()
                .when(!inline, |row| row.flex_col())
                .child(div().flex_none().pt_1().when(inline, |title| title.w(rems(6.5))).child(section_title(heading)))
                .child(buttons.when(inline, |row| row.flex_1()))
        };
        if !self.layer_choices.is_empty()
        {
            let mut mapping = div().flex().flex_col().gap_1();
            let conflict = self.conflict();
            let previous = self.warning_for.replace(conflict.map(|(_, owner)| owner.index));
            if let Some((choice, owner)) = conflict
            {
                // @brief 새 경고로 단추가 밀릴 때만 다시 맞춰 이후의 수동 스크롤을 보존한다.
                if previous != Some(owner.index)
                {
                    choice.target.request();
                }
                let warning = owner.warning(&self.name, &choice.name);
                mapping = mapping.child(div().id("catalog-layer-conflict").accessibility_id("catalog-layer-conflict")
                    .role(Role::Alert).aria_label(warning.clone()).child(warning)
                    .px_2().py_1().text_size(rems(13. / 16.)).bg(rgb(0xffefed)).text_color(rgb(0x952219)));
            }
            panel = panel.child(mapping.child(group("기존 층 대응", self.buttons(false, scroll, cx))));
        }
        if !self.material_choices.is_empty()
        {
            panel = panel.child(group("재료 대응", self.buttons(true, scroll, cx)));
        }
        panel.child(self.actions(scroll, cx))
    }

    /// @brief 선택지 다음에 검토와 복귀를 두고 두 단추가 초점을 받을 때마다 전체를 표시한다.
    fn actions(&self, scroll: &ScrollHandle, cx: &mut Context<CatalogView>) -> Div
    {
        let button = |id: &'static str, title: &'static str|
        {
            div().id(id).accessibility_id(id).role(Role::Button).aria_label(title)
                .border_1().border_color(rgb(0x8298aa)).rounded(px(4.)).px_2().py_1()
                .cursor_pointer().bg(rgb(0xf8fafc)).hover(|style| style.bg(rgb(0xdceaf8)))
                .focus(|style| style.underline().border_color(rgb(0x125ba3))).child(title)
        };
        let editor = self.thickness.entity_id();
        let review = button("catalog-review-layer", "층 변경 검토")
            .track_focus(&self.review_target.focus).bg(rgb(0xdceaf8))
            .on_click(cx.listener(move |view, _, window, cx|
            {
                if matches!(&view.editor, Some(super::ReviewEditor::Layer(layer)) if layer.thickness.entity_id() == editor)
                {
                    view.review_layer(window, cx);
                }
            }));
        let cancel = button("catalog-close-layer", "이전 후보로 돌아가기")
            .track_focus(&self.close_target.focus)
            .on_click(cx.listener(move |view, _, window, cx|
            {
                if matches!(&view.editor, Some(super::ReviewEditor::Layer(layer)) if layer.thickness.entity_id() == editor)
                {
                    view.request(Destination::Return, window, cx);
                }
            }));
        div().flex().flex_wrap().gap_2()
            .child(self.review_target.track(scroll, review))
            .child(self.close_target.track(scroll, cancel))
    }
}

#[cfg(test)]
mod tests
{
    use super::heading;
    use serde_json::json;

    /// @brief 원문에는 없는 두께를 검토에서 지정해도 제조사가 발행한 값으로 표시하지 않는다.
    #[test]
    fn conductor_keeps_source_unknown_after_review()
    {
        let copper = json!({"role":"conductor","thickness_mm":null});
        let reviewed = json!({"thickness_mm":0.035});
        assert_eq!(heading("L4", &copper, &reviewed), "L4 · 층 설정 · 도체 · 원문 미정 · 직전 검토 0.035 mm");
    }

    /// @brief 원문을 따르는 유전체와 사용자가 미정으로 둔 유전체를 구별한다.
    #[test]
    fn published_thickness_survives_an_explicit_unknown()
    {
        let prepreg = json!({"role":"dielectric","thickness_mm":0.21});
        let unknown = json!({"thickness_mm":null});
        assert_eq!(heading("P", &prepreg, &prepreg), "P · 층 설정 · 유전체 · 원문 0.21 mm · 직전 검토 0.21 mm");
        assert_eq!(heading("P", &prepreg, &unknown), "P · 층 설정 · 유전체 · 원문 0.21 mm · 직전 검토 미정");
    }
}
