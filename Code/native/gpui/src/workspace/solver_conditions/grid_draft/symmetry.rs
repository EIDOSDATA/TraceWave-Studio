//! @brief 급전 PEC 대칭면의 축과 좌표를 편집하고 미정 원문을 보존한다.

use super::{Workspace, control, section_title};
use crate::note::Note;
use gpui::{Context, Div, Entity, FocusHandle, Role, div, prelude::*, px, rgb};
use serde_json::Value;
use tracewave_core::{DesktopPecPlane, Error, Result};

const FIELD: &str = "settings.symmetry_plane";

pub(super) struct SymmetryDraft
{
    axis: Option<&'static str>,
    position: Entity<Note>,
}

impl SymmetryDraft
{
    pub(super) fn new(record: &Value, cx: &mut Context<Workspace>) -> Self
    {
        let axis = ["x", "y"].into_iter().find(|axis| record["axis"] == *axis);
        let coordinate = &record["position_mm"];
        let value = if coordinate.is_number() { coordinate.to_string() } else { String::new() };
        let position = cx.new(|cx| Note::new("solver-pec-position", "PEC 면 좌표 (mm)", cx).with_tab_index(46).with_value(value));
        Self { axis, position }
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
        let options = [
            ("solver-pec-unset", "대칭면 미정", None),
            ("solver-pec-x", "X축 PEC", Some("x")),
            ("solver-pec-y", "Y축 PEC", Some("y")),
        ];
        div().flex().flex_col().gap_2().child(section_title("급전 PEC 대칭면"))
            .child(div().flex().flex_wrap().gap_2().children(options.into_iter().enumerate().map(|(index, (id, title, axis))| {
                let active = self.axis == axis;
                control(id, title, 43 + index as isize).role(Role::RadioButton).aria_selected(active)
                    .when(active, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx| view.set_pec_axis(axis, cx)))
            })))
            .when(self.axis.is_some(), |pane| pane
                .child(div().max_w(px(260.)).child(self.position.clone()))
                .child(super::unsupported("solver-pec-blocked",
                    "PEC 대칭 반영역은 조건만 저장합니다. 전체 영역의 일반 PEC 경계로 대체하지 않으며 네이티브 계산은 차단됩니다.")))
    }
}

impl Workspace
{
    fn set_pec_axis(&mut self, axis: Option<&'static str>, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if let Some(draft) = view.grid_draft.as_mut().filter(|draft| !draft.composing(cx))
            {
                draft.symmetry.axis = axis;
                view.error = None;
                cx.notify();
            }
        }
    }
}
