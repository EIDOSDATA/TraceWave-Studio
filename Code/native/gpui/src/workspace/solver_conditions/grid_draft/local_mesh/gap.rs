//! @brief 명시 간극의 이름과 모델 좌표를 국부 격자 초안에서 편집한다.

use super::{AXES, Workspace, issue};
use crate::{note::Note, workspace::FocusTarget};
use gpui::{Context, Div, Entity, FocusHandle, Window, div, prelude::*, px};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};

pub(super) struct GapTarget
{
    name: Entity<Note>,
    coordinates: [Entity<Note>; 6],
    input_focus: Vec<FocusTarget>,
}

/// @brief 편집과 이탈 확인에서 축, 좌표 방향과 단위를 같은 이름으로 표시한다.
pub(super) fn coordinate_title(index: usize) -> String
{
    let (_, axis) = AXES[index / 2];
    let side = if index % 2 == 0
    {
        "시작"
    }
    else
    {
        "끝"
    };
    format!("{axis} {side} (mm)")
}

impl GapTarget
{
    pub(super) fn new(previous: &Value, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let name = cx.new(|cx| Note::new("solver-local-gap-name", "간극 이름", cx).with_tab_index(60)
            .with_value(previous["name"].as_str().unwrap_or_default().to_owned()));
        let coordinates = std::array::from_fn(|index| {
            let source = &previous["bounds_mm"][index / 2][index % 2];
            let initial = super::initial_number(source);
            cx.new(|cx| Note::new(format!("solver-local-gap-coordinate-{index}"), coordinate_title(index), cx)
                .with_tab_index(61 + index as isize).with_value(initial))
        });
        let input_focus = std::iter::once(&name).chain(&coordinates)
            .map(|input| FocusTarget::for_input(input.read(cx).focus.clone(), window, cx)).collect();
        Self { name, coordinates, input_focus }
    }

    pub(super) fn composing(&self, cx: &Context<Workspace>) -> bool
    {
        std::iter::once(&self.name).chain(&self.coordinates).any(|input| input.read(cx).committed_value().is_none())
    }

    pub(super) fn name_focus(&self, cx: &Context<Workspace>) -> FocusHandle
    {
        self.name.read(cx).focus.clone()
    }

    /// @brief 이름과 X·Y·Z 시작 및 끝 좌표를 실제 편집 순서로 읽는다.
    pub(super) fn review_inputs(&self) -> (&Entity<Note>, &[Entity<Note>; 6])
    {
        (&self.name, &self.coordinates)
    }

    pub(super) fn focus_error(&self, path: &str, cx: &Context<Workspace>) -> Option<FocusHandle>
    {
        if path.ends_with(".name")
        {
            return Some(self.name_focus(cx));
        }
        if !path.contains(".bounds_mm")
        {
            return None;
        }
        let index = (0..self.coordinates.len()).find(|index| path.ends_with(&format!(".bounds_mm[{}][{}]", index / 2, index % 2)))
            .unwrap_or_default();
        Some(self.coordinates[index].read(cx).focus.clone())
    }

    pub(super) fn render(&self) -> Div
    {
        div().flex().flex_col().gap_2().child(self.input_focus[0].track_input(self.name.clone()))
            .child(div().flex().flex_wrap().gap_2().children(self.coordinates.iter().zip(&self.input_focus[1..])
                .map(|(coordinate, focus)| focus.track_input(coordinate.clone()).min_w(px(145.)).flex_1())))
    }

    /// @brief 기존 표현이 같은 좌표는 그대로 사용하고 축마다 시작과 끝을 검증한다.
    pub(super) fn fields(&self, index: usize, previous: &Value, cx: &Context<Workspace>) -> Result<Map<String, Value>>
    {
        let name = self.name.read(cx).committed_value().ok_or(Error::Conflict("간극 이름의 문자 조합을 완료하십시오."))?;
        if name.is_empty() || name.trim() != name || name.chars().count() > 64 || name.chars().any(char::is_control)
        {
            return Err(issue(index, "간극 이름은 양끝 공백이나 제어 문자 없이 64자 이내로 입력하십시오.", "name"));
        }
        let mut bounds = Vec::with_capacity(3);
        for (axis, inputs) in self.coordinates.chunks_exact(2).enumerate()
        {
            let mut values = [0.0; 2];
            for (side, input) in inputs.iter().enumerate()
            {
                let raw = input.read(cx).committed_value().ok_or(Error::Conflict("간극 좌표의 문자 조합을 완료하십시오."))?;
                values[side] = raw.trim().parse::<f64>().ok().filter(|value| (-1000.0..=1000.0).contains(value))
                    .ok_or_else(|| issue(index, "간극 좌표는 −1000~1000 mm의 숫자여야 합니다.", &format!("bounds_mm[{axis}][{side}]")))?;
            }
            if values[0] >= values[1]
            {
                return Err(issue(index, "간극 끝 좌표는 시작 좌표보다 커야 합니다.", &format!("bounds_mm[{axis}][1]")));
            }
            let stored: [Value; 2] = std::array::from_fn(|side| {
                let old = &previous["bounds_mm"][axis][side];
                if old.as_f64() == Some(values[side]) { old.clone() } else { json!(values[side]) }
            });
            bounds.push(stored);
        }
        Ok(Map::from_iter([("kind".to_owned(), json!("gap")), ("name".to_owned(), json!(name)), ("bounds_mm".to_owned(), json!(bounds))]))
    }
}
