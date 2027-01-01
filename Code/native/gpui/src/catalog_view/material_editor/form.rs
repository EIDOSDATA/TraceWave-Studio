//! @brief 물성의 값과 출처를 구별하고 수정할 수치와 근거를 관측 원문보다 먼저 배치한다.

use super::{CatalogView, FIELDS, MaterialEditor, Mode, ReviewEditor, label, observation_label, option};
use crate::catalog_view::Destination;
use serde_json::Value;
use gpui::{Context, Div, Role, ScrollHandle, div, prelude::*, px, rems, rgb};

impl Mode
{
    /// @brief 다른 탭에서도 미정값과 관측값, 직접 입력한 수치를 구분할 수 있게 한다.
    fn caption(self) -> &'static str
    {
        match self
        {
            Self::Missing => "미정",
            Self::Catalog => "관측값",
            Self::User => "직접 입력",
        }
    }
}

/// @brief 다른 탭에서도 채택한 원문과 수치를 확인하되 미정과 직접 입력에는 참고 수치를 섞지 않는다.
fn property_title(short: &str, mode: Mode, item: Option<&Value>, observed: &str) -> String
{
    if mode == Mode::Catalog && !observed.is_empty()
        && let Some(item) = item
        && let (Some(number), Some(record)) = (item[observed].as_f64(), item["id"].as_str())
    {
        return format!("{short} · 관측값 {number} · {record}");
    }
    format!("{short} · {}", mode.caption())
}

impl MaterialEditor
{
    /// @brief 탭을 옮겨도 보류한 수치와 근거는 편집기에 남겨 둔다.
    fn tabs(&self, cx: &mut Context<CatalogView>) -> gpui::Stateful<Div>
    {
        let mut tabs = div().id("catalog-material-properties").role(Role::TabList)
            .aria_label("재료 설정 항목").flex().flex_wrap().gap_1();
        let properties = FIELDS.iter().zip(&self.properties).map(|(field, property)|
        {
            let item = property.observation.as_ref().map(|detail| &detail["item"]);
            property_title(field.1, property.mode, item, field.2)
        });
        for (index, title) in properties.chain(["적용 층".to_owned(), "적용 대역".to_owned()]).enumerate()
        {
            tabs = tabs.child(option("catalog-material-property", index, title, index == self.active, Role::Tab)
                .text_size(rems(13. / 16.))
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    if !view.committed(window, cx)
                    {
                        return;
                    }
                    if let Some(ReviewEditor::Material(editor)) = &mut view.editor
                    {
                        editor.select_tab(index);
                        view.scroll.set_offset(Default::default());
                        cx.notify();
                    }
                })));
        }
        tabs
    }

    /// @brief 상수 모델의 적용 대역은 제조사가 관측한 주파수와 별도로 입력한다.
    pub(in crate::catalog_view) fn panel(&self, scroll: &ScrollHandle, cx: &mut Context<CatalogView>) -> gpui::Stateful<Div>
    {
        let mut panel = div().id(("catalog-material-input", self.name.note.entity_id())).accessibility_id("catalog-material-input")
            .role(Role::Group).aria_label("관측 물성 재료 설정").flex().flex_col().gap_2()
            .child(self.name.show(scroll)).child(self.tabs(cx));
        if self.active == FIELDS.len()
        {
            panel = panel.child(self.layer_options(cx));
        }
        else if self.active == FIELDS.len() + 1
        {
            panel = panel.child(div().grid().grid_cols(2).gap_2()
                .child(self.band.min.show(scroll)).child(self.band.max.show(scroll)))
                .child(self.band.reason.show(scroll));
        }
        else
        {
            panel = panel.child(self.property_options(scroll, cx));
        }
        let review = div().id("catalog-review-material").accessibility_id("catalog-review-material")
            .role(Role::Button).aria_label("재료 후보 검토").track_focus(&self.review.focus)
            .border_1().border_color(rgb(0x1464ce)).rounded(px(4.)).px_2().py_1().cursor_pointer()
            .bg(rgb(0xdceaf8)).focus(|style| style.underline().border_color(rgb(0x125ba3)))
            .child("재료 후보 검토")
            .on_click(cx.listener(|view, _, window, cx| view.review_material(window, cx)));
        let close = div().id("catalog-close-material").accessibility_id("catalog-close-material")
            .role(Role::Button).aria_label("이전 화면으로 돌아가기").track_focus(&self.cancel.focus)
            .border_1().border_color(rgb(0x8298aa)).rounded(px(4.)).px_2().py_1().cursor_pointer()
            .bg(rgb(0xf8fafc)).focus(|style| style.underline().border_color(rgb(0x125ba3)))
            .child("이전 화면으로 돌아가기")
            .on_click(cx.listener(|view, _, window, cx| view.request(Destination::Return, window, cx)));
        panel.child(div().flex().flex_wrap().gap_2()
            .child(self.review.track(scroll, review)).child(self.cancel.track(scroll, close)))
    }

    /// @brief 검토할 값만 입력으로 취급하며 관측 원문에 없는 물성은 자동 선택하지 않는다.
    fn property_options(&self, scroll: &ScrollHandle, cx: &mut Context<CatalogView>) -> Div
    {
        let property = &self.properties[self.active];
        let (_, short, observed, frequency, _) = FIELDS[self.active];
        let available = property.observation.as_ref().is_some_and(|detail| detail["item"][observed].is_number());
        let tab_id = self.tab_id;
        let mut modes = div().id(format!("catalog-material-modes-{tab_id}")).flex().flex_wrap().gap_1();
        let choices = [(Mode::Missing, "미정"), (Mode::Catalog, "관측값 사용"), (Mode::User, "직접 입력")];
        for (index, (mode, title)) in choices.into_iter().enumerate()
        {
            if mode == Mode::Catalog && !available
            {
                continue;
            }
            let active = self.active;
            let button = option("catalog-material-mode", index, title.to_owned(), mode == property.mode, Role::Button)
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    if !matches!(&view.editor, Some(ReviewEditor::Material(editor)) if editor.tab_id == tab_id)
                        || !view.committed(window, cx)
                    {
                        return;
                    }
                    if let Some(ReviewEditor::Material(editor)) = &mut view.editor
                    {
                        editor.properties[active].mode = mode;
                        if mode == Mode::User
                        {
                            editor.properties[active].value.note.read(cx).focus.clone().focus(window, cx);
                        }
                        cx.notify();
                    }
                }));
            modes = if mode == Mode::Catalog
            {
                let target = &self.search.adopt;
                modes.child(target.track(scroll, button.track_focus(&target.focus)))
            }
            else
            {
                modes.child(button)
            };
        }
        let mut fields = div().flex().flex_col().gap_2().child(modes);
        if property.mode == Mode::User
        {
            fields = fields.child(div().grid().grid_cols(2).gap_2()
                .child(property.value.show(scroll)).child(property.reason.show(scroll)));
        }
        if !observed.is_empty()
        {
            if let Some(detail) = &property.observation
            {
                let item = &detail["item"];
                let text = observation_label(item, short, observed, frequency);
                let method = detail["properties"]["properties"][observed]["method"]["value"].as_str().unwrap_or("미정");
                let axis = detail["properties"]["record_context"]["axis"].as_str().unwrap_or("미정");
                fields = fields.child(div().flex().flex_col().gap_1().p_2().bg(rgb(0xe8eff7))
                    .child(label("catalog-material-observed", text))
                    .child(label("catalog-material-conditions", format!("시험법 {method} · 방향 {axis}")))
                    .child(label("catalog-material-source-digest", format!("SHA-256 {}", item["raw_sha256"].as_str().unwrap_or("")))));
            }
            fields = fields.child(self.observation_picker(scroll, cx));
        }
        fields
    }
}

#[cfg(test)]
mod tests
{
    use super::{Mode, property_title};
    use serde_json::json;

    /// @brief 두 물성의 출처를 바꾸지 않고 참고만 하는 관측값은 선택 결과에서 제외한다.
    #[test]
    fn material_tabs_keep_independent_observations()
    {
        let dk = json!({"id":"A", "dk":4.33, "df":0.013});
        let df = json!({"id":"B", "dk":3.9, "df":0.007});
        assert_eq!(property_title("Dk", Mode::Catalog, Some(&dk), "dk"), "Dk · 관측값 4.33 · A");
        assert_eq!(property_title("Df", Mode::Catalog, Some(&df), "df"), "Df · 관측값 0.007 · B");
        assert_eq!(property_title("Df", Mode::Missing, Some(&df), "df"), "Df · 미정");
        assert_eq!(property_title("Df", Mode::User, Some(&df), "df"), "Df · 직접 입력");
    }
}
