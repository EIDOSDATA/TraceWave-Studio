//! @brief 층 편집의 입력 순서와 중복 연결 안내를 스크롤 영역 안에서 유지한다.

use super::{CatalogView, LayerInput};
use crate::catalog_view::{Destination, label, section_title};
use gpui::{Context, Div, Role, ScrollHandle, div, prelude::*, px, rgb};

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
                .child(label("catalog-layer-input-name", format!("{} · 층 설정", self.name)))
                .child(label("catalog-thickness-help", "두 칸을 비우면 원문으로 돌아갑니다. 근거만 쓰면 두께를 미정으로 둡니다.".into())
                    .text_size(px(13.)).text_color(rgb(0x40556c))))
            .child(fields);
        let group = |heading, buttons: Div|
        {
            div().flex().gap_1().min_w_0()
                .when(!inline, |row| row.flex_col())
                .child(div().flex_none().pt_1().when(inline, |title| title.w(px(104.))).child(section_title(heading)))
                .child(buttons.when(inline, |row| row.flex_1()))
        };
        if !self.layer_choices.is_empty()
        {
            let mut mapping = div().flex().flex_col().gap_1();
            if let Some((choice, owner)) = self.conflict()
            {
                let warning = owner.warning(&self.name, &choice.name);
                mapping = mapping.child(div().id("catalog-layer-conflict").accessibility_id("catalog-layer-conflict")
                    .role(Role::Alert).aria_label(warning.clone()).child(warning)
                    .px_2().py_1().text_size(px(13.)).bg(rgb(0xffefed)).text_color(rgb(0x952219)));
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
