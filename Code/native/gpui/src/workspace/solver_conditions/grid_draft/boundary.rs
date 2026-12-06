//! @brief 격자 초안에서 여섯 면의 경계를 고르거나 미정으로 남긴다.

use super::{Workspace, control, label, section_title};
use super::super::FACES;
use crate::workspace::{named_control, scroll_focus};
use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Stateful, Subscription, Window, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::{Error, Result};

const MODES: [&str; 4] = ["PML_8", "MUR", "PEC", "PMC"];
pub(super) const FIELD_PATH: &str = "settings.boundary_conditions";

pub(super) struct BoundaryDraft
{
    values: [Option<&'static str>; FACES.len()],
    active: usize,
    face_focus: [FocusHandle; FACES.len()],
    pub(super) apply_focus: FocusHandle,
    anchor: ScrollAnchor,
    _scroll: [Subscription; 2],
}

impl BoundaryDraft
{
    pub(super) fn new(raw: &Value, scroll: ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let values = std::array::from_fn(|index| MODES.into_iter().find(|mode| raw[index] == *mode));
        let face_focus: [FocusHandle; FACES.len()] = std::array::from_fn(|index|
            cx.focus_handle().tab_index(47 + index as isize).tab_stop(true));
        let apply_focus = cx.focus_handle().tab_index(60).tab_stop(true);
        let anchor = ScrollAnchor::for_handle(scroll);
        let reveal = [scroll_focus(&face_focus[0], &anchor, window, cx), scroll_focus(&apply_focus, &anchor, window, cx)];
        Self { values, active: 0, face_focus, apply_focus, anchor, _scroll: reveal }
    }

    /// @brief 여섯 경계를 전부 지정한 경우에만 공개 조건에 배열을 전달한다.
    pub(super) fn values(&self) -> Result<Option<[&'static str; FACES.len()]>>
    {
        if self.values.iter().all(Option::is_none)
        {
            return Ok(None);
        }
        if self.values.iter().any(Option::is_none)
        {
            return Err(Error::FieldContext { cause: Box::new(Error::Schema("경계를 저장하려면 여섯 면의 조건을 모두 지정하십시오.")),
                path: FIELD_PATH });
        }
        Ok(Some(self.values.map(|mode| mode.unwrap_or_default())))
    }

    pub(super) fn focus_error(&mut self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.active = self.values.iter().position(Option::is_none).unwrap_or(self.active);
        self.anchor.scroll_to(window, cx);
        self.face_focus[self.active].focus(window, cx);
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let controls = FACES.into_iter().enumerate().map(|(index, face)| {
            let title = format!("{face} · {}", self.values[index].unwrap_or("미정"));
            named_control(format!("solver-boundary-face-{index}"), title, 47 + index as isize)
                .track_focus(&self.face_focus[index]).aria_selected(index == self.active)
                .when(index == self.active, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |view, _, _, cx| view.change_boundary(|draft| draft.active = index, cx)))
        });
        let options = MODES.into_iter().enumerate().map(|(index, mode)| {
            let selected = self.values[self.active] == Some(mode);
            named_control(format!("solver-boundary-mode-{mode}"), mode, 53 + index as isize).role(Role::RadioButton)
                .aria_label(format!("{} 경계 {mode}", FACES[self.active])).aria_selected(selected)
                .when(selected, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |view, _, _, cx| view.change_boundary(|draft| {
                    draft.values[draft.active] = Some(mode);
                }, cx)))
        });
        div().id("solver-boundary-anchor").anchor_scroll(Some(self.anchor.clone())).flex().flex_col().gap_1()
            .child(section_title("여섯 면 경계"))
            .child(div().flex().flex_wrap().gap_2().children(controls))
            .child(label("solver-boundary-active", format!("{} 경계 조건", FACES[self.active])))
            .child(div().flex().flex_wrap().gap_2().children(options))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("solver-boundary-fill", "모든 면을 PML_8로 지정", 57)
                    .on_click(cx.listener(|view, _, _, cx| view.change_boundary(|draft| draft.values.fill(Some("PML_8")), cx))))
                .child(control("solver-boundary-clear", "모든 면을 미정으로", 58)
                    .on_click(cx.listener(|view, _, _, cx| view.change_boundary(|draft| draft.values.fill(None), cx)))))
    }
}

impl Workspace
{
    fn change_boundary(&mut self, change: impl FnOnce(&mut BoundaryDraft), cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if let Some(draft) = &mut view.grid_draft
            {
                change(&mut draft.boundary);
                view.error = None;
                cx.notify();
            }
        }
    }
}
