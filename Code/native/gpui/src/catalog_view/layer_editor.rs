//! @brief 도체층과 재료 대응, 원문 두께와 사용자 변경 근거를 함께 검토한다.

use super::{CatalogView, LayerInput, ReviewEditor, section_title};
use crate::note::Note;
use gpui::{Context, Role, Window, div, prelude::*, px, rgb};
use serde_json::{Value, json};

impl CatalogView
{
    /// @brief 선택한 후보층의 원문 키를 유지하고 두께, 기존 층과 재료에 대응한다.
    pub(super) fn edit_layer(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        let (Some(draft), Some(review), Some(workspace)) = (&self.draft, &self.review, &self.workspace) else
        {
            return;
        };
        let layer = &draft["layers"][index];
        let Some(key) = layer["key"].as_str().map(str::to_owned) else
        {
            return;
        };
        let name = layer["name"].as_str().unwrap_or(&key).to_owned();
        let context = match workspace.read(cx).pcb_selection_context()
        {
            Ok(context) => context,
            Err(error) =>
            {
                self.failure = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        if context["revision_id"] != review.input["expected_revision"]
        {
            self.failure = Some("E_CONFLICT 후보의 기준 개정이 바뀌었습니다. 원문을 다시 검토하십시오.".to_owned());
            cx.notify();
            return;
        }
        let specification = &review.input["specification"];
        let existing = &specification["thickness_overrides"][&key];
        let existing_layer = specification["layer_ids"].get(&key).cloned();
        let material = specification["material_assignments"].get(&key).cloned();
        let layer_choices = context["layers"].as_array().into_iter().flatten().filter(|old| old["role"] == layer["role"])
            .filter_map(|old| Some((old["id"].clone(),format!("{} ({}층)",old["name"].as_str()?,old["order"].as_u64()?+1))))
            .collect();
        let material_choices = context["materials"].as_array().into_iter().flatten()
            .filter_map(|material| Some((material["id"].clone(),material["name"].as_str()?.to_owned()))).collect();
        let millimeters = existing["value_mm"].as_f64().map(|value| value.to_string()).unwrap_or_default();
        let why = existing["reason"].as_str().unwrap_or_default().to_owned();
        let thickness = cx.new(|cx| Note::new("catalog-layer-thickness","두께 (mm)",cx).with_value(millimeters));
        let reason = cx.new(|cx| Note::new("catalog-layer-reason","두께 변경 근거",cx).with_value(why));
        thickness.read(cx).focus.clone().focus(window,cx);
        self.scroll.set_offset(Default::default());
        self.editor = Some(ReviewEditor::Layer(LayerInput {key,name,thickness,reason,existing_layer,material,layer_choices,material_choices}));
        self.failure = None;
        cx.notify();
    }

    /// @brief 값과 근거를 후보에 반영하고 새 검토 해시를 받는다.
    pub(super) fn review_layer(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.committed(window, cx)
        {
            return;
        }
        let (Some(ReviewEditor::Layer(edit)), Some(review)) = (&self.editor,&self.review) else
        {
            return;
        };
        let value = edit.thickness.read(cx).value().trim();
        let reason = edit.reason.read(cx).value();
        let mut invalid = edit.thickness.clone();
        let result = (|| -> tracewave_core::Result<Value>
        {
            let mut input = review.input.clone();
            let specification = &mut input["specification"];
            if !value.is_empty() || !reason.trim().is_empty()
            {
                let millimeters = if value.is_empty()
                {
                    None
                }
                else
                {
                    Some(value.parse::<f64>().ok().filter(|value| value.is_finite() && *value > 0.0)
                        .ok_or(tracewave_core::Error::Schema("층의 두께는 양의 유한한 mm 수치여야 합니다."))?)
                };
                if reason.trim().is_empty()
                {
                    invalid = edit.reason.clone();
                    return Err(tracewave_core::Error::Schema("층 두께를 바꾼 근거를 입력하세요."));
                }
                specification["thickness_overrides"][&edit.key] = json!({"value_mm":millimeters,"reason":reason});
            }
            else if let Some(overrides) = specification.get_mut("thickness_overrides").and_then(Value::as_object_mut)
            {
                overrides.remove(&edit.key);
                if overrides.is_empty() && let Some(fields) = specification.as_object_mut()
                {
                    fields.remove("thickness_overrides");
                }
            }
            for (field, choice) in [("layer_ids", &edit.existing_layer), ("material_assignments", &edit.material)]
            {
                if let Some(choice) = choice
                {
                    specification[field][&edit.key] = choice.clone();
                }
                else if let Some(entries) = specification.get_mut(field).and_then(Value::as_object_mut)
                {
                    entries.remove(&edit.key);
                }
            }
            Ok(input)
        })();
        if result.is_err()
        {
            invalid.read(cx).focus.clone().focus(window, cx);
            self.scroll.set_offset(Default::default());
        }
        if self.review_changes(result, cx)
        {
            self.editor = None;
            self.query.read(cx).focus.clone().focus(window, cx);
            self.scroll.set_offset(Default::default());
        }
    }
}

/// @brief 기존 층과 재료를 독립적으로 대응하고 선택 여부를 표식과 접근성 이름으로 전달한다.
pub(super) fn layer_choices(layer: &LayerInput, cx: &mut Context<CatalogView>) -> gpui::Div
{
    let mut panel = div().flex().flex_col().gap_1();
    for (material, options, active) in [(false,&layer.layer_choices,&layer.existing_layer),(true,&layer.material_choices,&layer.material)]
    {
        if options.is_empty()
        {
            continue;
        }
        let (id, heading, fallback, tab) = if material
        {
            ("catalog-layer-material", "재료 대응", "기존 재료 연결 유지", 286)
        }
        else
        {
            ("catalog-layer-map", "기존 층 대응", "새 층", 30)
        };
        let mut choices = vec![(None,fallback.to_owned())];
        choices.extend(options.iter().map(|(id,name)| (Some(id.clone()),name.clone())));
        if material
        {
            choices.push((Some(Value::Null),"재료 지정 해제".to_owned()));
        }
        let mut row = div().flex().flex_wrap().gap_1();
        for (index,(selection,name)) in choices.into_iter().enumerate()
        {
            let selected = selection == *active;
            let (accessibility_name, caption, background) = if selected
            {
                (format!("{name} 선택됨"), format!("✓ {name}"), 0xdceaf8)
            }
            else
            {
                (name.clone(), name, 0xf8fafc)
            };
            row = row.child(div().id((id,index)).accessibility_id(format!("{id}-{index}"))
                .role(Role::Button).aria_label(accessibility_name).tab_index(tab + index as isize)
                .px_2().py_0p5().rounded(px(4.)).border_1().border_color(rgb(0x8298aa))
                .focus(|style| style.border_color(rgb(0x125ba3))).bg(rgb(background)).cursor_pointer()
                .child(caption).on_click(cx.listener(move |view, _, _, cx|
                {
                    if let Some(ReviewEditor::Layer(layer)) = &mut view.editor
                    {
                        if material
                        {
                            layer.material = selection.clone();
                        }
                        else
                        {
                            layer.existing_layer = selection.clone();
                        }
                        cx.notify();
                    }
                })));
        }
        panel = panel.child(section_title(heading)).child(row);
    }
    panel
}
