//! @brief 기존 층과 재료의 대응 목록에 개별 초점과 연결 상태를 유지한다.

use super::usage::Usage;
use super::{CatalogView, LayerInput, ReviewEditor};
use crate::scroll_target::Target;
use gpui::{Context, Div, Role, ScrollHandle, div, prelude::*, px, rgb};
use serde_json::Value;

/// @brief 선택하지 않음과 명시적 재료 해제를 구분한다. 재료는 여러 층이 공유할 수 있다.
pub(super) struct Choice
{
    pub(super) selection: Option<Value>,
    pub(super) name: String,
    pub(super) used_by: Option<Usage>,
    pub(super) target: Target,
}

impl Choice
{
    /// @brief 계층과 재료에 따라 사용할 수 있는 첫 선택과 해제 동작을 구성한다.
    pub(super) fn new(selection: Option<Value>, name: String, used_by: Option<Usage>, target: Target) -> Self
    {
        Self { selection, name, used_by, target }
    }

    /// @brief 역할이 같은 층만 표시하고 이미 연결된 행도 수정할 수 있도록 사용처를 함께 둔다.
    pub(super) fn layers(
        context: &Value, draft: &Value, mapping: &Value, key: &str, role: &Value, target: &mut impl FnMut() -> Target,
    ) -> Vec<Self>
    {
        let mut choices = Vec::new();
        for old in context["layers"].as_array().into_iter().flatten().filter(|old| old["role"] == *role)
        {
            let (Some(name), Some(order)) = (old["name"].as_str(), old["order"].as_u64()) else
            {
                continue;
            };
            if choices.is_empty()
            {
                choices.push(Self::new(None, "새 층".to_owned(), None, target()));
            }
            let usage = Usage::other(draft, mapping, key, &old["id"]);
            let title = format!("{name} ({}층)", order + 1);
            choices.push(Self::new(Some(old["id"].clone()), title, usage, target()));
        }
        choices
    }

    /// @brief 같은 재료를 다시 지정하는 경우와 기존 재료 연결을 유지하는 경우를 구분한다.
    pub(super) fn materials(context: &Value, target: &mut impl FnMut() -> Target) -> Vec<Self>
    {
        let mut choices = Vec::new();
        for material in context["materials"].as_array().into_iter().flatten()
        {
            let Some(name) = material["name"].as_str() else
            {
                continue;
            };
            if choices.is_empty()
            {
                choices.push(Self::new(None, "기존 재료 연결 유지".to_owned(), None, target()));
            }
            choices.push(Self::new(Some(material["id"].clone()), name.to_owned(), None, target()));
        }
        if !choices.is_empty()
        {
            choices.push(Self::new(Some(Value::Null), "재료 지정 해제".to_owned(), None, target()));
        }
        choices
    }

    /// @brief 다른 후보의 연결은 선택 전부터 표시하고 중복 선택에는 글자와 테두리를 함께 쓴다.
    fn caption(&self, active: bool) -> (String, String)
    {
        let mut name = self.name.clone();
        if let Some(owner) = &self.used_by
        {
            name.push_str(&format!(" · {} 연결됨", owner.name));
        }
        if active
        {
            (format!("{name} 선택됨"), format!("✓ {name}"))
        }
        else
        {
            (name.clone(), name)
        }
    }
}

impl LayerInput
{
    /// @brief 기존 층을 지정한 경우에만 중복을 판정한다. 이전 검토의 연결을 덮어쓰지 않는다.
    pub(super) fn conflict(&self) -> Option<(&Choice, &Usage)>
    {
        let id = self.existing_layer.as_ref()?;
        let choice = self.layer_choices.iter().find(|choice| choice.selection.as_ref() == Some(id))?;
        Some((choice, choice.used_by.as_ref()?))
    }

    /// @brief 단면에도 중복 대상이 보이도록 검토를 마친 행의 인덱스를 반환한다.
    pub(in crate::catalog_view) fn occupied_row(&self) -> Option<usize>
    {
        self.conflict().map(|(_, owner)| owner.index)
    }

    /// @brief 단추 순서와 접근성 ID는 새 층 또는 연결 유지를 첫 항목으로 둔다.
    pub(super) fn buttons(&self, material: bool, scroll: &ScrollHandle, cx: &mut Context<CatalogView>) -> Div
    {
        let (id, choices, active) = if material
        {
            ("catalog-layer-material", &self.material_choices, &self.material)
        }
        else
        {
            ("catalog-layer-map", &self.layer_choices, &self.existing_layer)
        };
        let editor = self.thickness.entity_id();
        let mut row = div().flex().flex_wrap().gap_1().min_w_0();
        for (index, choice) in choices.iter().enumerate()
        {
            let selected = choice.selection == *active;
            let (label, caption) = choice.caption(selected);
            let value = choice.selection.clone();
            let button = div().id((id, index)).accessibility_id(format!("{id}-{index}"))
                .role(Role::Button).aria_label(label).track_focus(&choice.target.focus)
                .px_2().py_0p5().rounded(px(4.)).border_1().border_color(rgb(0x8298aa))
                .bg(rgb(0xf8fafc)).cursor_pointer().hover(|style| style.bg(rgb(0xe8eff7)))
                .when(selected, |style| style.bg(rgb(0xdceaf8)))
                .when(selected && choice.used_by.is_some(), |style|
                {
                    style.bg(rgb(0xffefed)).text_color(rgb(0x952219)).border_color(rgb(0xb43a32))
                })
                .focus(|style| style.border_color(rgb(0x125ba3)).underline())
                .child(caption).on_click(cx.listener(move |view, _, _, cx|
                {
                    if let Some(ReviewEditor::Layer(layer)) = &mut view.editor
                        && layer.thickness.entity_id() == editor
                    {
                        if material
                        {
                            layer.material = value.clone();
                        }
                        else
                        {
                            layer.existing_layer = value.clone();
                        }
                        cx.notify();
                    }
                }));
            row = row.child(choice.target.track(scroll, button));
        }
        row
    }
}
