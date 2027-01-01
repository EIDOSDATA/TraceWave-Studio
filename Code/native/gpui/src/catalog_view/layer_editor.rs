//! @brief 도체층과 재료 대응, 원문 두께와 사용자 변경 근거를 함께 검토한다.

use super::{CatalogView, ReviewEditor};
use crate::note::Note;
use crate::scroll_target::Target;
use choices::Choice;
use gpui::{AppContext, Context, Entity, Window};
use serde_json::{Value, json};
use std::cell::Cell;

mod choices;
mod panel;
mod usage;

/// @brief 아직 검토하지 않은 대응과 입력값은 직전 검토 후보에서 분리한다.
pub(super) struct LayerInput
{
    pub(super) key: String,
    name: String,
    heading: String,
    warning_for: Cell<Option<usize>>,
    pub(super) thickness: Entity<Note>,
    pub(super) reason: Entity<Note>,
    /// @brief 같은 원문을 다시 조회해도 마지막으로 거절한 값과 근거의 위치를 유지한다.
    pub(super) rejection: Option<(Entity<Note>, String)>,
    existing_layer: Option<Value>,
    material: Option<Value>,
    layer_choices: Vec<Choice>,
    material_choices: Vec<Choice>,
    thickness_target: Target,
    reason_target: Target,
    review_target: Target,
    close_target: Target,
}

impl LayerInput
{
    /// @brief 미지정 재료 진단에서 진입하면 현재 선택된 재료 대응으로 이동한다. 연결값은 변경하지 않는다.
    pub(super) fn focus_material(&self, window: &mut Window, cx: &mut Context<CatalogView>)
    {
        if let Some(choice) = self.material_choices.iter().find(|choice| choice.selection == self.material)
        {
            choice.target.request();
            choice.target.focus.focus(window, cx);
        }
    }
}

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
        let heading = panel::heading(&name, layer, &review.candidate["candidate_layers"][index]);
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
        let millimeters = existing["value_mm"].as_f64().map(|value| value.to_string()).unwrap_or_default();
        let why = existing["reason"].as_str().unwrap_or_default().to_owned();
        let thickness = cx.new(|cx| Note::new("catalog-layer-thickness", "두께 (mm)", cx)
            .with_tab_index(22).with_value(millimeters));
        let reason = cx.new(|cx| Note::new("catalog-layer-reason", "두께 변경 근거", cx)
            .with_tab_index(23).with_value(why));
        let thickness_focus = thickness.read(cx).focus.clone();
        let reason_focus = reason.read(cx).focus.clone();
        let thickness_target = Target::new(thickness_focus.clone(), window, cx);
        let reason_target = Target::new(reason_focus, window, cx);
        thickness_focus.focus(window, cx);
        let mut next = 24;
        let mut target = ||
        {
            let handle = cx.focus_handle().tab_index(next).tab_stop(true);
            next += 1;
            Target::new(handle, window, cx)
        };
        let layer_choices = Choice::layers(&context, draft, &specification["layer_ids"], &key, &layer["role"], &mut target);
        let material_choices = Choice::materials(&context, &mut target);
        self.scroll.set_offset(Default::default());
        self.editor = Some(ReviewEditor::Layer(LayerInput {
            key, name, heading, warning_for: Cell::new(None), thickness, reason, rejection: None,
            existing_layer, material, layer_choices, material_choices,
            thickness_target, reason_target, review_target: target(), close_target: target(),
        }));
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
        let (Some(ReviewEditor::Layer(edit)), Some(review)) = (&mut self.editor,&self.review) else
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
        edit.rejection = None;
        if let Err(error) = result
        {
            self.failure = None;
            invalid.read(cx).focus.clone().focus(window, cx);
            edit.rejection = Some((invalid, error.to_string()));
            self.scroll.set_offset(Default::default());
            cx.notify();
            return;
        }
        if let Some((choice, _)) = edit.conflict()
        {
            self.failure = None;
            // @brief 검토 단추에서 위로 돌아올 때 경고가 선택지 위로 밀리지 않게 위에서부터 맞춘다.
            self.scroll.set_offset(Default::default());
            choice.target.request();
            choice.target.focus.focus(window, cx);
            cx.notify();
            return;
        }
        if self.review_changes(result, cx)
        {
            self.editor = None;
            self.query.read(cx).focus.clone().focus(window, cx);
            self.scroll.set_offset(Default::default());
        }
    }
}
