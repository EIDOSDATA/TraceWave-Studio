//! @brief 여섯 경계의 원문과 지정 상태를 구분하고 선택한 면에만 조건을 적용한다.

use super::{Workspace, control, label, section_title};
use super::super::FACES;
use crate::workspace::input_review::{Comparison, changed};
use crate::workspace::{FocusTarget, Pane, named_control, named_control_frame};
use gpui::{AccessibleAction, Context, Div, Role, Stateful, Window, div, prelude::*, px, rgb};
use serde_json::Value;
use tracewave_core::{Error, Result};

mod selection;
use selection::Selection;

const MODES: [&str; 4] = ["PML_8", "MUR", "PEC", "PMC"];
pub(super) const FIELD_PATH: &str = "settings.boundary_conditions";
type Faces = [Option<&'static str>; FACES.len()];

pub(super) struct BoundaryDraft
{
    initial: Faces,
    values: Faces,
    selection: Selection,
    focus: [FocusTarget; 12],
}

/// @brief 생략한 원문을 그대로 유지하고 형식이 다른 경계를 모두 미정으로 바꾸지 않는다.
fn saved(raw: &Value) -> Result<Faces>
{
    if raw.is_null()
    {
        return Ok([None; FACES.len()]);
    }
    let values = std::array::from_fn(|index| MODES.into_iter().find(|mode| raw[index] == *mode));
    if raw.as_array().map(Vec::len) != Some(FACES.len()) || values.iter().any(Option::is_none)
    {
        return Err(Error::FieldContext
        {
            cause: Box::new(Error::Unsupported("원래 여섯 경계를 확인할 수 없어 조건을 바꾸지 않았습니다.")),
            path: FIELD_PATH,
        });
    }
    Ok(values)
}

/// @brief 일부만 지정한 초안은 저장하지 않으며 다른 면에 물리 값을 채우지 않는다.
fn complete(values: Faces) -> Result<Option<[&'static str; FACES.len()]>>
{
    if values.iter().all(Option::is_none)
    {
        return Ok(None);
    }
    if values.iter().any(Option::is_none)
    {
        return Err(Error::FieldContext
        {
            cause: Box::new(Error::Schema("경계를 저장하려면 여섯 면의 조건을 모두 지정하십시오.")),
            path: FIELD_PATH,
        });
    }
    Ok(Some(values.map(|mode| mode.unwrap_or_default())))
}

/// @brief 저장할 수 없는 일부 지정 상태도 버리기 전에 여섯 면의 원래 순서로 비교한다.
fn compare_faces(initial: Faces, current: Faces, rows: &mut Vec<Comparison>) -> bool
{
    let count = rows.len();
    for (index, face) in FACES.into_iter().enumerate()
    {
        let before = initial[index].unwrap_or("미정");
        let after = current[index].unwrap_or("미정");
        rows.extend(changed(&format!("{face} 경계"), before, after));
    }
    rows.len() != count
}

impl super::GridDraft
{
    /// @brief 검토 창이나 다른 작업을 거쳐 돌아온 경우 기존 초점은 유지하고 접근성 경로만 갱신한다.
    pub(in crate::workspace::solver_conditions) fn prepare_boundary(&mut self, window: &Window)
    {
        let boundary = &mut self.boundary;
        if !boundary.focus[boundary.selection.face].handle().is_rendered(window)
        {
            boundary.selection = Selection::new(boundary.selection.face);
            self.actions.renew();
        }
    }
}

impl BoundaryDraft
{
    /// @brief 면과 모드 및 일괄 조작의 초점 위치를 개별 추적한다.
    pub(super) fn new(raw: &Value, window: &mut Window, cx: &mut Context<Workspace>) -> Result<Self>
    {
        let values = saved(raw)?;
        let focus = std::array::from_fn(|index| FocusTarget::new(47 + index as isize, window, cx));
        Ok(Self { initial: values, values, selection: Selection::new(0), focus })
    }

    /// @brief 면 선택만 바꾼 경우는 제외하고 복귀하면 선택한 면과 초점을 일치시킨다.
    pub(super) fn review_changes(&self, rows: &mut Vec<Comparison>, _cx: &Context<Workspace>) -> Option<gpui::FocusHandle>
    {
        compare_faces(self.initial, self.values, rows).then(|| self.focus[self.selection.face].handle())
    }

    pub(super) fn values(&self) -> Result<Option<[&'static str; FACES.len()]>>
    {
        complete(self.values)
    }

    /// @brief 지정하지 않은 첫 면으로 돌아가 나머지 선택을 보존한다.
    pub(super) fn focus_error(&mut self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.selection.reject(self.values);
        self.focus[self.selection.face].focus(window, cx);
    }

    /// @brief 각 면은 한 행으로 고정하고 좁은 창에서는 조건 선택을 표 아래로 배치한다.
    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let count = self.values.iter().flatten().count();
        let state = match count
        {
            0 => "미정 · 입력을 비워 둡니다.".to_owned(),
            6 => "여섯 면 모두 지정 · 저장 후 미리보기에서 경계 위치를 확인하세요.".to_owned(),
            _ => format!("여섯 면 중 {count}면 지정 · 나머지 면을 지정하거나 모두 미정으로 두세요."),
        };
        let faces = div().min_w(px(285.)).flex_1().flex().flex_col()
            .child(div().grid().grid_cols(3).px_2().py_1().bg(rgb(0xedf2f8))
                .child("경계면").child("조건").child("준비 상태"))
            .children(FACES.into_iter().enumerate().map(|(index, face)|
            {
                let mode = self.values[index].unwrap_or("미정");
                let ready = if self.values[index].is_some() { "지정됨" } else { "입력 필요" };
                let selected = self.selection.face == index;
                let row = named_control_frame(format!("solver-boundary-face-{index}"),
                    format!("{face} · {mode} · {ready}"), 47 + index as isize)
                    .aria_selected(selected).w_full().grid().grid_cols(3).rounded(px(0.))
                    .border_color(rgb(0xd5deea)).bg(rgb(0xffffff))
                    .when(selected, |button| button.bg(rgb(0xe7f1ff)).text_color(rgb(0x1157b3)))
                    .focus(|button| button.border_color(rgb(0x1464ce)))
                    .child(face).child(mode).child(ready);
                self.action(index, row, cx)
            }));
        let choices = div().min_w(px(230.)).flex_1().flex().flex_col().gap_2()
            .child(label("solver-boundary-active", format!("{} 경계 조건 · {}",
                FACES[self.selection.face], self.values[self.selection.face].unwrap_or("미정"))))
            .child(div().flex().flex_wrap().gap_1().children(MODES.into_iter().enumerate().map(|(index, mode)|
            {
                let selected = self.values[self.selection.face] == Some(mode);
                let option = named_control(format!("solver-boundary-mode-{mode}"), mode, 53 + index as isize)
                    .role(Role::RadioButton).aria_label(format!("{} 경계 {mode}", FACES[self.selection.face]))
                    .aria_toggled(selected.into()).aria_selected(selected)
                    .when(selected, |button| button.bg(rgb(0xdceaf8)).text_color(rgb(0x1157b3)));
                self.action(6 + index, option, cx)
            })))
            .child(self.action(10, control("solver-boundary-fill", "모든 면을 PML_8로 지정", 57), cx))
            .child(self.action(11, control("solver-boundary-clear", "모든 면을 미정으로", 58), cx))
            .child(label("solver-boundary-policy", "일반 PEC 경계와 급전 대칭면은 별도 조건입니다.".to_owned()));
        div().id(self.selection.id()).flex().flex_col().gap_1().text_sm().text_color(rgb(0x20344c))
            .child(section_title("해석 영역의 경계").text_sm())
            .child(label("solver-boundary-readiness", state).p_2()
                .bg(rgb(if (1..6).contains(&count) { 0xfff6e6 } else { 0xf4f7fb })))
            .child(div().flex().flex_wrap().gap_3().child(faces).child(choices))
    }

    /// @brief 접근성 선택과 클릭 모두 같은 초점과 원문 보존 규칙을 사용한다.
    fn action(&self, index: usize, control: Stateful<Div>, cx: &mut Context<Workspace>) -> Div
    {
        let selection = self.selection;
        let invoke = cx.listener(move |view, _: &(), window, cx| view.select_boundary(selection, index, window, cx));
        self.focus[index].track(control
            .on_click(cx.listener(move |view, _, window, cx| view.select_boundary(selection, index, window, cx)))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| invoke(&(), window, cx)))
    }
}

impl Workspace
{
    /// @brief 조합 중에는 선택을 바꾸지 않는다. 일괄 지정은 사용자가 해당 조작을 선택했을 때만 한다.
    fn select_boundary(&mut self, selection: Selection, index: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.pane != Pane::Conditions || self.has_input_review()
        {
            return;
        }
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        if let Some(draft) = view.grid_draft.as_mut().filter(|draft| !draft.composing(cx))
        {
            let boundary = &mut draft.boundary;
            if selection != boundary.selection || !boundary.focus.get(index).is_some_and(|target| target.handle().is_rendered(window))
            {
                return;
            }
            match index
            {
                0..=5 => boundary.selection.select(index),
                6..=9 => boundary.values[selection.face] = Some(MODES[index - 6]),
                10 => boundary.values.fill(Some("PML_8")),
                11 => boundary.values.fill(None),
                _ => return,
            }
            boundary.focus[index].focus(window, cx);
            if index >= 6
            {
                super::RejectedInput::clear_group(&mut view.error, &mut draft.rejected);
            }
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests;
