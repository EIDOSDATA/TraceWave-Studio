//! @brief 기존 격자 수량과 경계를 편집하고 새 이름의 조건으로 적용한다.

use super::{Workspace, control, label, rows, section_title, text, uuid};
use crate::note::Note;
use crate::workspace::{FocusTarget, TargetDeparture, input_review::Comparison};
use super::departure::{AppliedInput, RejectedInput};
use gpui::{Context, Div, Entity, FocusHandle, KeyDownEvent, Role, ScrollHandle, Stateful, Window,
    div, prelude::*, px};
use serde_json::Value;
use tracewave_core::{DesktopGridSettings, Error, MoveReceipt, Project, Result};
use uuid::Uuid;

mod air;
mod boundary;
mod departure;
pub(super) mod feedback;
mod local_mesh;
mod symmetry;
use air::AirDraft;
use boundary::BoundaryDraft;
use local_mesh::LocalMeshDraft;
use symmetry::SymmetryDraft;

/// @brief 저장할 수 있는 조건과 네이티브 계산 가능 여부를 구분한다.
fn unsupported(id: &'static str, message: &'static str) -> gpui::Stateful<Div>
{
    div().id(id).accessibility_id(id).role(Role::Status).aria_label(message)
        .p_2().bg(gpui::rgb(0xfff6e6)).text_sm().text_color(gpui::rgb(0x804000)).child(message)
}

const FIELDS: [(&str, &str, &str, &str); 5] = [
    ("solver-grid-name", "새 조건 이름", "name", "condition.name"),
    ("solver-grid-size", "최대 셀 크기 (mm)", "grid_mm", "settings.grid_mm"),
    ("solver-grid-padding", "공기 여유 (mm)", "air_padding_mm", "settings.air_padding_mm"),
    ("solver-grid-curve", "곡선 근사 오차 (mm)", "curve_tolerance_mm", "settings.curve_tolerance_mm"),
    ("solver-grid-subdivisions", "최소 분할 (개, 비우면 미정)", "feature_subdivisions", "settings.feature_subdivisions"),
];

pub(super) struct GridDraft
{
    revision: Uuid,
    source: Uuid,
    source_name: String,
    command: Uuid,
    inputs: [Entity<Note>; FIELDS.len()],
    initial: [String; FIELDS.len()],
    input_focus: [FocusTarget; FIELDS.len()],
    rejected: Option<RejectedInput<FocusHandle>>,
    air: AirDraft,
    symmetry: SymmetryDraft,
    boundary: BoundaryDraft,
    local: LocalMeshDraft,
    apply_focus: FocusHandle,
}

impl GridDraft
{
    fn new(record: &Value, targets: &[Value], revision: Uuid, scroll: ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Result<Self>
    {
        let source = uuid(&record["id"]).ok_or(Error::Integrity("격자 초안의 기준 조건 ID가 없습니다."))?;
        let inputs = std::array::from_fn(|index| {
            let (id, title, key, _) = FIELDS[index];
            let value = &record["settings"][key];
            let initial = if value.is_number() { value.to_string() } else { String::new() };
            cx.new(|cx| Note::new(id, title, cx).with_tab_index(34 + index as isize).with_value(initial))
        });
        let initial = inputs.each_ref().map(|input| input.read(cx).value().to_owned());
        let input_focus = inputs.each_ref().map(|input| FocusTarget::for_input(input.read(cx).focus.clone(), window, cx));
        let air = AirDraft::new(&record["settings"]["mesh_policy"], window, cx);
        let symmetry = SymmetryDraft::new(&record["settings"]["symmetry_plane"], window, cx);
        let boundary = BoundaryDraft::new(&record["settings"]["boundary_conditions"], window, cx)?;
        let local = LocalMeshDraft::new(rows(&record["settings"]["local_mesh"]), targets, scroll, cx);
        let apply_focus = cx.focus_handle().tab_index(90).tab_stop(true);
        Ok(Self { revision, source, source_name: text(&record["name"]).to_owned(), command: Uuid::new_v4(), inputs, air, symmetry, boundary,
            initial, input_focus, rejected: None, local, apply_focus })
    }

    /// @brief 입력 중인 문자를 확정하기 전에 편집 항목을 숨기거나 초안을 닫지 않는다.
    fn composing(&self, cx: &Context<Workspace>) -> bool
    {
        self.local.composing(cx) || self.air.composing(cx) || self.symmetry.composing(cx)
            || self.inputs.iter().any(|input| input.read(cx).committed_value().is_none())
    }

    fn apply(&self, project: &mut Project, cx: &Context<Workspace>) -> Result<MoveReceipt>
    {
        let [Some(name), Some(grid), Some(padding), Some(curve), Some(subdivisions)] =
            self.inputs.each_ref().map(|input| input.read(cx).committed_value()) else
        {
            return Err(Error::Conflict("입력 중인 문자 조합을 완료하십시오."));
        };
        let number = |input: &str, path| input.trim().parse::<f64>().ok().filter(|number| number.is_finite())
            .ok_or_else(|| Error::FieldContext { cause: Box::new(Error::Unit("밀리미터 단위의 유한한 숫자를 입력하십시오.")), path });
        if self.local.composing(cx) || self.air.composing(cx) || self.symmetry.composing(cx)
        {
            return Err(Error::Conflict("입력 중인 문자 조합을 완료하십시오."));
        }
        let subdivisions = subdivisions.trim();
        let feature_subdivisions = if subdivisions.is_empty()
        {
            None
        }
        else
        {
            Some(subdivisions.parse::<u64>().map_err(|_| Error::FieldContext {
                cause: Box::new(Error::Unit("최소 분할 수를 정수로 입력하십시오.")), path: FIELDS[4].3,
            })?)
        };
        let local = self.local.changed_rules(cx)?;
        project.apply_desktop_solver_grid(self.revision, self.source, self.command, name, DesktopGridSettings {
            grid_mm: number(grid, FIELDS[1].3)?,
            air_padding_mm: number(padding, FIELDS[2].3)?,
            curve_tolerance_mm: number(curve, FIELDS[3].3)?,
            feature_subdivisions,
            graded_air: self.air.value(cx)?,
            pec_plane: self.symmetry.value(cx)?,
            boundary_conditions: self.boundary.values()?,
            local_mesh: local.as_deref(),
        })
    }

    /// @brief 격자 편집 필드와 고정 명령 영역에 같은 초안의 진단만 표시한다.
    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> (Div, Stateful<Div>)
    {
        let error = error.filter(|_|
        {
            self.rejected.as_ref().is_none_or(|issue|
            {
                self.review_input(cx).is_some_and(|input| issue.current(&input.comparisons).is_some())
            })
        });
        let body = div().flex().flex_col().gap_2()
            .child(label("solver-grid-source", format!("새 격자 조건 · 기준 조건 {}", self.source_name)))
            .child(self.field(0, error))
            .child(div().flex().flex_wrap().gap_2().children((1..FIELDS.len()).map(|index|
            {
                self.field(index, error).flex_1().min_w(px(195.))
            })))
            .child(self.air.render(cx))
            .child(self.symmetry.render(cx))
            .child(self.boundary.render(cx))
            .child(self.local.render(cx))
            .child(label("solver-grid-estimate-policy",
                "셀 수와 메모리는 저장 후 미리보기에서 추정합니다. 격자 설정만으로 수렴이나 RF 정확도를 판정할 수 없습니다.".to_owned())
                .bg(gpui::rgb(0xfff6e6)).p_2())
            .on_key_down(cx.listener(Workspace::grid_draft_key));
        let command = self.command;
        let actions = div().id(format!("solver-grid-actions-{command}")).accessibility_id("solver-grid-actions")
            .role(Role::Group).aria_label("격자 조건 편집").flex_none().w_full().flex().items_center()
            .gap_2().px_3().py_2().bg(gpui::rgb(0xffffff)).border_t_1().border_color(gpui::rgb(0xd5deea))
            .child(control("solver-grid-apply", "새 조건 적용", 90).track_focus(&self.apply_focus).flex_none()
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    if view.current_grid_draft(command)
                    {
                        view.apply_grid_draft(window, cx);
                    }
                })))
            .child(control("solver-grid-cancel", "취소", 91).flex_none()
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    if view.current_grid_draft(command)
                    {
                        view.cancel_grid_draft(window, cx);
                    }
                })))
            .when_some(feedback::other(error), |bar, notice| bar.child(div().flex_1().min_w_0().child(notice)))
            .on_key_down(cx.listener(Workspace::grid_draft_key));
        (body, actions)
    }

    fn focus_error(&mut self, error: &Error, window: &mut Window, cx: &mut Context<Workspace>) -> String
    {
        if let Error::FieldContext { path, .. } = error
        {
            if let Some(index) = FIELDS.iter().position(|(_, _, _, key)| key == path)
            {
                self.inputs[index].read(cx).focus.clone().focus(window, cx);
            }
            else if *path == boundary::FIELD_PATH
            {
                self.boundary.focus_error(window, cx);
            }
            else if let Some(focus) = self.air.error_focus(path, cx).or_else(|| self.symmetry.error_focus(path, cx))
            {
                focus.focus(window, cx);
            }
            return format!("{error} · {path}");
        }
        if let Error::Diagnostic { details, .. } = error
        {
            if let Some(path) = details["field_path"].as_str()
            {
                self.local.focus_error(path, window, cx);
                return format!("{error} · {path}");
            }
        }
        error.to_string()
    }
}

impl Workspace
{
    /// @brief 취소한 뒤 같은 조건을 다시 열어도 이전 초안에서 온 적용과 취소는 받지 않는다.
    fn current_grid_draft(&self, command: Uuid) -> bool
    {
        self.pane == super::Pane::Conditions && !self.has_input_review()
            && self.conditions.as_ref().and_then(|view| view.grid_draft.as_ref())
                .is_some_and(|draft| draft.command == command)
    }

    /// @brief 본문과 고정 명령 영역에서 같은 순서로 국부 편집과 전체 초안을 닫는다.
    fn grid_draft_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if event.keystroke.key == "escape"
        {
            self.escape_grid_draft(window, cx);
        }
    }

    pub(super) fn open_grid_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some(revision) = view.revision().filter(|revision| *revision == self.project.head()) else
        {
            return;
        };
        let Some(record) = super::rows(&view.report["saved"]).iter().find(|record| uuid(&record["id"]) == view.selected) else
        {
            return;
        };
        match GridDraft::new(record, rows(&view.report["local_mesh_targets"]), revision, self.scroll.clone(), window, cx)
        {
            Ok(draft) =>
            {
                self.scroll.set_offset(Default::default());
                draft.inputs[0].read(cx).focus.clone().focus(window, cx);
                view.grid_draft = Some(draft);
                view.error = None;
            }
            Err(error) => view.error = Some(error.to_string()),
        }
        cx.notify();
    }

    pub(super) fn apply_grid_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some(draft) = &mut view.grid_draft else
        {
            return;
        };
        let review = draft.review_input(cx);
        match draft.apply(&mut self.project, cx)
        {
            Ok(receipt) =>
            {
                view.pending = Some((draft.command, receipt.new_revision));
                view.applied_input = review.map(AppliedInput::new);
                view.grid_draft = None;
                view.error = None;
                self.scroll.set_offset(Default::default());
                if let Some(focus) = &self.save_revision_focus
                {
                    focus.focus(window, cx);
                }
            }
            Err(error) =>
            {
                self.scroll.set_offset(Default::default());
                let previous = window.focused(cx);
                view.error = Some(draft.focus_error(&error, window, cx));
                let focus = window.focused(cx).filter(|focus| Some(focus) != previous.as_ref());
                let field = view.error.as_deref().and_then(feedback::field).map(|index| FIELDS[index].1);
                draft.rejected = review.zip(focus).map(|(form, focus)| RejectedInput::new(form.comparisons, focus, field));
            }
        }
        cx.notify();
    }

    fn escape_grid_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(draft) = self.conditions.as_ref().and_then(|view| view.grid_draft.as_ref()) else
        {
            return;
        };
        if draft.composing(cx)
        {
            return;
        }
        if draft.local.is_editing()
        {
            self.cancel_local_rule(window, cx);
        }
        else
        {
            self.cancel_grid_draft(window, cx);
        }
        cx.stop_propagation();
    }

    /// @brief 취소 단추와 국부 편집을 끝낸 뒤의 Esc에 같은 변경 확인을 적용한다.
    fn cancel_grid_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.request_target_departure(TargetDeparture::Dismiss, window, cx)
        {
            self.discard_grid_draft(window, cx);
        }
    }

    /// @brief 명시적으로 버리거나 입력이 없을 때만 기존 조건으로 복귀한다.
    pub(in crate::workspace) fn discard_grid_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if view.grid_draft.as_ref().is_some_and(|draft| draft.composing(cx))
            {
                return;
            }
            view.grid_draft = None;
            view.error = None;
            view.grid_focus.focus(window, cx);
            cx.notify();
        }
    }

    /// @brief 프로젝트 저장 뒤 새 조건의 ID를 선택하고 저장 조건 제목으로 돌아간다.
    pub(in crate::workspace) fn save_solver_conditions(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.can_leave_band_adoption(window, cx)
        {
            return;
        }
        let status = self.finish_edit();
        if let Some(view) = &mut self.conditions
        {
            match status
            {
                Ok(()) =>
                {
                    view.refresh(&self.project);
                    self.scroll.set_offset(Default::default());
                    if self.pane == super::Pane::SolverReview
                    {
                        view.review.focus(window, cx);
                    }
                    else
                    {
                        view.focus.focus(window, cx);
                    }
                }
                Err(error) => view.error = Some(error.to_string()),
            }
        }
        cx.notify();
    }
}
