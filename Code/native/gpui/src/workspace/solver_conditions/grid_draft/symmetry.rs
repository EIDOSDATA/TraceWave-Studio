//! @brief 급전 PEC 대칭면의 축과 좌표를 편집하고 미정 원문을 보존한다.

use super::{Workspace, control, section_title};
use crate::note::Note;
use crate::workspace::FocusTarget;
use crate::workspace::input_review::{Comparison, changed};
use gpui::{Context, Div, Entity, FocusHandle, Role, Window, div, prelude::*, px, rgb};
use serde_json::Value;
use tracewave_core::{DesktopPecPlane, Error, Result};

const FIELD: &str = "settings.symmetry_plane";
const POSITION: &str = "PEC 면 좌표 (mm)";
const OPTIONS: [(&str, &str, Option<&str>); 3] = [
    ("solver-pec-unset", "대칭면 미정", None),
    ("solver-pec-x", "X축 PEC", Some("x")),
    ("solver-pec-y", "Y축 PEC", Some("y")),
];

pub(super) struct SymmetryDraft
{
    initial_axis: Option<&'static str>,
    initial: String,
    axis: Option<&'static str>,
    position: Entity<Note>,
    axis_focus: [FocusTarget; OPTIONS.len()],
    position_focus: FocusTarget,
}

/// @brief 축만 바꿀 때 동일한 좌표를 중복 표시하지 않고 미정과 빈 입력을 구분한다.
fn compare_plane(
    initial_axis: Option<&str>, initial: &str, axis: Option<&str>, current: &str, rows: &mut Vec<Comparison>,
) -> Option<usize>
{
    let before = OPTIONS.iter().position(|(_, _, saved)| *saved == initial_axis)?;
    let after = OPTIONS.iter().position(|(_, _, selected)| *selected == axis)?;
    rows.extend(changed("급전 PEC 대칭면", OPTIONS[before].1, OPTIONS[after].1));
    let previous = initial_axis.map_or("미정", |_| initial);
    let next = axis.map_or("미정", |_| current);
    rows.extend(changed(POSITION, previous, next));
    (before != after).then_some(after)
}

impl SymmetryDraft
{
    /// @brief 대칭면 원문과 축별 초점을 저장하고 좌표 편집기의 초점 이동을 추적한다.
    pub(super) fn new(record: &Value, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let axis = ["x", "y"].into_iter().find(|axis| record["axis"] == *axis);
        let coordinate = &record["position_mm"];
        let initial = if coordinate.is_number()
        {
            coordinate.to_string()
        }
        else
        {
            String::new()
        };
        let position = cx.new(|cx| Note::new("solver-pec-position", POSITION, cx).with_tab_index(46).with_value(initial.clone()));
        let axis_focus = std::array::from_fn(|index| FocusTarget::new(43 + index as isize, window, cx));
        let position_focus = FocusTarget::for_input(position.read(cx).focus.clone(), window, cx);
        Self { initial_axis: axis, initial, axis, position, axis_focus, position_focus }
    }

    /// @brief 조합 중이거나 수정한 좌표로 복귀하고 좌표가 숨겨졌으면 축 선택으로 돌아간다.
    pub(super) fn review_changes(&self, rows: &mut Vec<Comparison>, cx: &Context<Workspace>) -> Option<FocusHandle>
    {
        let input = self.position.read(cx);
        let selection = compare_plane(self.initial_axis, &self.initial, self.axis, input.value(), rows);
        if self.axis.is_some() && (input.committed_value().is_none() || input.value() != self.initial)
        {
            return Some(self.position_focus.handle());
        }
        selection.map(|index| self.axis_focus[index].handle())
    }

    pub(super) fn composing(&self, cx: &Context<Workspace>) -> bool
    {
        self.axis.is_some() && self.position.read(cx).committed_value().is_none()
    }

    pub(super) fn error_focus(&self, path: &str, cx: &Context<Workspace>) -> Option<FocusHandle>
    {
        (path == FIELD && self.axis.is_some()).then(|| self.position.read(cx).focus.clone())
    }

    pub(super) fn value(&self, cx: &Context<Workspace>) -> Result<Option<DesktopPecPlane>>
    {
        let Some(axis) = self.axis else
        {
            return Ok(None);
        };
        let position_mm = self.position.read(cx).committed_value().and_then(|raw| raw.trim().parse::<f64>().ok())
            .filter(|value| value.is_finite()).ok_or_else(|| Error::FieldContext {
                cause: Box::new(Error::Unit("PEC 면 좌표를 밀리미터 단위의 유한한 숫자로 입력하십시오.")), path: FIELD,
            })?;
        Ok(Some(DesktopPecPlane { axis, position_mm }))
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        div().flex().flex_col().gap_2().child(section_title("급전 PEC 대칭면"))
            .child(div().flex().flex_wrap().gap_2().children(OPTIONS.into_iter().enumerate().map(|(index, (id, title, axis))|
            {
                let active = self.axis == axis;
                self.axis_focus[index].track(control(id, title, 43 + index as isize).role(Role::RadioButton).aria_selected(active)
                    .when(active, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx| view.set_pec_axis(axis, cx))))
            })))
            .when(self.axis.is_some(), |pane| pane
                .child(self.position_focus.track_input(self.position.clone()).max_w(px(260.)))
                .child(super::unsupported("solver-pec-blocked",
                    "PEC 대칭 반영역은 조건만 저장합니다. 전체 영역의 일반 PEC 경계로 대체하지 않으며 네이티브 계산은 차단됩니다.")))
    }
}

#[cfg(test)]
mod tests;

impl Workspace
{
    fn set_pec_axis(&mut self, axis: Option<&'static str>, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if let Some(draft) = view.grid_draft.as_mut().filter(|draft| !draft.composing(cx))
            {
                draft.symmetry.axis = axis;
                super::RejectedInput::clear_group(&mut view.error, &mut draft.rejected);
                cx.notify();
            }
        }
    }
}
