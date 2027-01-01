//! @brief 활성 설치 시나리오의 선택, 검토, 전환 및 저장을 개별 동작으로 처리한다.

use super::{Pane, Workspace, control, label, named_control_frame, scroll_focus, section_title};
use crate::note::Note;
use crate::scroll_target::Target;
use gpui::{
    App, Context, Div, Entity, FocusHandle, ScrollHandle, SharedString,
    Stateful, Window, prelude::*,
};
use model::{Baseline, Review, Selection};
use tracewave_core::{Error, Result};
use uuid::Uuid;

mod conditions;
mod creation;
mod create_view;
mod draft;
mod model;
mod summary;
mod view;

pub(super) use draft::Origin;

#[cfg(test)]
mod creation_tests;
#[cfg(test)]
mod tests;

/// @brief 검토 단계에서는 활성화와 입력 복귀를, 적용 단계에서는 저장만 제공한다.
#[derive(Clone, Copy)]
enum Action
{
    Select(Option<Uuid>),
    New,
    Preview,
    Edit,
    Apply,
    Save,
    Close,
    Stay,
    Discard,
}

/// @brief 입력을 확인하는 동안에도 원본 개정과 결과의 생성 개정을 유지한다.
pub(super) struct ScenarioEditor
{
    title: SharedString,
    source: Baseline,
    selected: Selection,
    datasets: Vec<String>,
    reason: Entity<Note>,
    review: Option<Review>,
    creation: Option<draft::Creation>,
    applied: Option<Uuid>,
    closing: Option<bool>,
    error: Option<String>,
    return_focus: Option<FocusHandle>,
    action_focus: FocusHandle,
    conditions_focus: FocusHandle,
    stay_focus: FocusHandle,
    scroll: ScrollHandle,
    reason_target: Target,
    choices_focus: Vec<Target>,
    returned_choice: Target,
}

impl ScenarioEditor
{
    /// @brief 검토 중인 입력이나 미저장 개정이 있으면 현재 화면을 유지한다.
    pub(super) fn prepare_switch(&mut self, cx: &mut Context<Workspace>) -> bool
    {
        if self.closing.is_some()
        {
            return false;
        }
        let unchanged = self.unchanged(cx);
        super::physical_navigation::can_leave(unchanged, self.review.is_some(), self.applied.is_some(),
            &mut self.error, cx)
    }

    /// @brief 설정 화면을 여러 번 옮겨도 처음 진입한 설계 도구로 초점을 되돌린다.
    pub(super) fn into_origin(self) -> Option<FocusHandle>
    {
        self.return_focus
    }

    /// @brief 후보 변경만으로 계산이나 저장 작업을 시작하지 않는다.
    fn open(workspace: &Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> Result<Self>
    {
        if workspace.pane != Pane::Design || workspace.design_is_editing()
        {
            return Err(Error::Conflict("설계에서 열린 편집을 마친 뒤 설치 시나리오를 여십시오."));
        }
        Self::from_saved(workspace, None, window.focused(cx), window, cx)
    }

    /// @brief 설계에서 진입하면 활성 환경을, 설치 조건에서 돌아오면 방금 확인한 후보를 선택한다.
    pub(super) fn from_saved(workspace: &Workspace, candidate: Option<Uuid>, return_focus: Option<FocusHandle>,
        window: &mut Window, cx: &mut Context<Workspace>) -> Result<Self>
    {
        let source = Baseline::read(&workspace.project)?;
        let selected = source.select(&workspace.project, candidate.or(source.active))?;
        let scroll = ScrollHandle::new();
        let reason = cx.new(|cx| Note::new("scenario-reason", "전환 사유", cx).with_tab_index(20));
        let focus = reason.read(cx).focus.clone();
        let reason_target = Target::new(focus.clone(), window, cx);
        let action_focus = cx.focus_handle().tab_index(21).tab_stop(true);
        let conditions_focus = cx.focus_handle().tab_index(22).tab_stop(true);
        let choices_focus = (0..source.choices.len()).map(|index|
        {
            Target::new(cx.focus_handle().tab_index(index as isize + 1).tab_stop(true), window, cx)
        }).collect();
        let returned_choice = Target::new(conditions_focus.clone(), window, cx);
        if candidate.is_some()
        {
            conditions_focus.focus(window, cx);
        }
        else if source.choices.len() == 1
        {
            action_focus.focus(window, cx);
        }
        else
        {
            focus.focus(window, cx);
        }
        let datasets = workspace.datasets.iter().map(|data|
        {
            format!("{} · 생성 개정 {} · 자료 {}", data.name, data.created_revision, data.id)
        }).collect();
        Ok(Self
        {
            title: workspace.title.clone(),
            source,
            selected,
            datasets,
            reason,
            review: None,
            creation: None,
            applied: None,
            closing: None,
            error: None,
            return_focus,
            action_focus,
            conditions_focus,
            stay_focus: cx.focus_handle().tab_index(1).tab_stop(true),
            scroll,
            reason_target,
            choices_focus,
            returned_choice,
        })
    }

    /// @brief 조합 중인 전환 사유는 검토나 적용에 사용하지 않는다.
    fn reason<'a>(&self, cx: &'a App) -> Result<&'a str>
    {
        self.reason.read(cx).committed_value().ok_or(Error::Conflict("조합 중인 전환 사유를 먼저 확정하십시오."))
    }

    /// @brief 취소와 본창 종료에서 선택한 후보와 미확정 사유를 확인한다.
    fn block(&mut self, closing: bool, window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        if self.applied.is_some()
        {
            if closing || self.creation.is_some()
            {
                self.error = Some("적용한 설치 개정을 저장한 뒤 닫으십시오.".to_owned());
                self.action_focus.focus(window, cx);
                cx.notify();
            }
            return closing || self.creation.is_some();
        }
        if self.unchanged(cx)
        {
            return false;
        }
        self.selected.expire_controls();
        self.closing = Some(closing);
        self.stay_focus.focus(window, cx);
        cx.notify();
        true
    }

    /// @brief 한 번 게시한 개정은 표시 갱신 또는 저장 실패 뒤에도 재적용하지 않는다.
    fn edit(&mut self, action: Action, workspace: &mut Workspace, window: &mut Window,
        cx: &mut Context<Workspace>) -> Result<()>
    {
        if self.closing.is_some() && !matches!(action, Action::Stay)
        {
            return Ok(());
        }
        if self.creation.is_some() && !matches!(action, Action::Save)
        {
            return self.edit_creation(action, workspace, window, cx);
        }
        match action
        {
            Action::New => self.begin_creation(Origin::List, window, cx)?,
            Action::Select(id) if self.review.is_none() =>
            {
                self.selected = self.source.select(&workspace.project, id)?;
            }
            Action::Preview if self.review.is_none() =>
            {
                let reason = self.reason(cx)?;
                let review = self.source.review(&workspace.project, &self.selected, reason);
                if review.is_err() && self.selected.id != self.source.active
                    && (reason.trim().is_empty() || reason.chars().count() > 512 || reason.contains('\0'))
                {
                    self.reason_target.request();
                    self.reason_target.focus.focus(window, cx);
                }
                self.review = Some(review?);
                self.scroll.set_offset(Default::default());
                self.action_focus.focus(window, cx);
            }
            Action::Edit if self.applied.is_none() =>
            {
                self.review = None;
                self.reason.read(cx).focus.clone().focus(window, cx);
            }
            Action::Apply if self.applied.is_none() =>
            {
                let review = self.review.as_ref().ok_or(Error::Conflict("선택한 환경을 먼저 검토하십시오."))?;
                self.applied = Some(review.apply(&mut workspace.project, self.selected.id, self.reason(cx)?)?);
                self.action_focus.focus(window, cx);
                workspace.sync_design(false)?;
            }
            Action::Save =>
            {
                let revision = self.applied.ok_or(Error::Conflict("시나리오를 검토하고 적용한 뒤 저장하십시오."))?;
                if revision != workspace.project.head()
                {
                    return Err(Error::Conflict("적용 후 개정이 바뀌었습니다. 설계에서 확인하십시오."));
                }
                workspace.finish_edit()?;
            }
            Action::Stay =>
            {
                self.closing = None;
                if self.review.is_some()
                {
                    self.action_focus.focus(window, cx);
                }
                else
                {
                    self.reason.read(cx).focus.clone().focus(window, cx);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl Workspace
{
    /// @brief 기존 시나리오와 기준 PCB를 모두 조회하는 버튼이다.
    pub(super) fn scenario_editor_button(&self, cx: &mut Context<Self>) -> Stateful<Div>
    {
        self.physical_entry(super::physical_navigation::Page::Scenario, "open-scenario-editor",
            Self::open_scenario_editor, cx)
    }

    /// @brief 설계 선택과 호출 초점을 유지한 채 활성 환경을 연다.
    pub(super) fn open_scenario_editor(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        match ScenarioEditor::open(self, window, cx)
        {
            Ok(editor) =>
            {
                self.cancel_board_drag(cx);
                self.scenario_editor = Some(editor);
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 창 종료 요청에서는 적용 후 저장되지 않은 상태도 보호한다.
    pub(super) fn block_scenario_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        self.scenario_editor.as_mut().is_some_and(|editor| editor.block(true, window, cx))
    }

    /// @brief 버튼과 키보드가 같은 경로에서 저장 성공, 입력 취소와 창 종료를 처리한다.
    fn scenario_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(mut editor) = self.scenario_editor.take() else
        {
            return;
        };
        let leave = match action
        {
            Action::Close => !editor.block(false, window, cx),
            Action::Discard => editor.closing.is_some(),
            _ =>
            {
                editor.error = editor.edit(action, self, window, cx).err().map(|error| error.to_string());
                if editor.error.is_none() && matches!(action, Action::New | Action::Preview | Action::Edit | Action::Apply | Action::Stay)
                {
                    editor.selected.expire_controls();
                }
                matches!(action, Action::Save) && editor.error.is_none() && editor.closing.is_none()
            }
        };
        if !leave
        {
            self.scenario_editor = Some(editor);
        }
        else if editor.closing == Some(true) && self.prepare_window_close(window, cx)
        {
            window.remove_window();
        }
        else if editor.creation.is_some() && editor.closing != Some(true)
        {
            self.resume_after_creation(editor, window, cx);
        }
        else if let Some(focus) = editor.return_focus
        {
            focus.focus(window, cx);
        }
        else
        {
            self.focus_saved_design(window, cx);
        }
        cx.notify();
    }
}
