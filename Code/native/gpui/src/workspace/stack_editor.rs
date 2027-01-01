//! @brief 기본 적층의 단면 검토, 명시적 적용 및 저장을 작업 영역에 연결한다.

use super::{Pane, Workspace, control};
use crate::{note::Note, scroll_target::Target};
use gpui::{
    App, Context, Div, Entity, FocusHandle, ScrollHandle, SharedString, Stateful,
    Subscription, Window, prelude::*,
};
use model::{Fields, Review, Source};
use tracewave_core::{Error, Result};
use uuid::Uuid;

mod model;
mod section;
mod selection;
mod table;
pub(super) use section::millimeters;
mod view;

#[cfg(test)]
mod tests;

/// @brief 입력 폐기를 확인한 뒤 수행할 동작은 확인창이 열려 있는 동안 변경하지 않는다.
#[derive(Clone, Copy, PartialEq)]
enum Departure
{
    Reset,
    Design,
    Window,
}

/// @brief 열린 프로젝트가 소유하는 적층 편집기다. 적용 후에는 저장만 재시도한다.
pub(super) struct StackEditor
{
    title: SharedString,
    source: Source,
    nominal: Entity<Note>,
    reason: Entity<Note>,
    scope: String,
    review: Option<Review>,
    applied: Option<Uuid>,
    error: Option<String>,
    departure: Option<(Departure, Uuid)>,
    return_focus: Option<FocusHandle>,
    resume_focus: Option<FocusHandle>,
    action_focus: FocusHandle,
    stay_focus: FocusHandle,
    scroll: ScrollHandle,
    selection: selection::Selection,
    nominal_target: Target,
    scope_targets: [Target; view::SCOPES.len()],
    reason_target: Target,
    _observers: Vec<Subscription>,
}

impl StackEditor
{
    /// @brief 검토 중인 입력이나 미저장 개정이 있으면 현재 화면을 유지한다.
    pub(super) fn prepare_switch(&mut self, cx: &mut Context<Workspace>) -> bool
    {
        if self.departure.is_some()
        {
            return false;
        }
        let unchanged = self.fields(cx).as_ref().ok() == Some(&self.source.fields);
        super::physical_navigation::can_leave(unchanged, self.review.is_some(), self.applied.is_some(),
            &mut self.error, cx)
    }

    /// @brief 설정 화면을 여러 번 옮겨도 처음 진입한 설계 도구로 초점을 되돌린다.
    pub(super) fn into_origin(self) -> Option<FocusHandle>
    {
        self.return_focus
    }

    /// @brief 읽은 원본과는 별도로 편집란을 만들고 변경 시 검토 유효성을 검사한다.
    fn new(source: Source, title: SharedString, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let return_focus = window.focused(cx);
        let nominal = cx.new(|cx| Note::new("stack-nominal", "명목 총두께 (mm)", cx)
            .with_value(source.fields.nominal.clone()).select_initial_value().with_tab_index(1));
        let reason = cx.new(|cx| Note::new("stack-reason", "변경 사유", cx).with_tab_index(5));
        let scope = source.fields.scope.clone();
        let scroll = ScrollHandle::new();
        let selection = selection::Selection::new(&source, window, cx);
        let nominal_target = Target::new(nominal.read(cx).focus.clone(), window, cx);
        let reason_target = Target::new(reason.read(cx).focus.clone(), window, cx);
        let scope_targets = std::array::from_fn(|index|
        {
            let focus = cx.focus_handle().tab_index(2 + index as isize).tab_stop(true);
            Target::new(focus, window, cx)
        });
        let mut observers = Vec::new();
        for note in [&nominal, &reason]
        {
            observers.push(cx.observe(note, |workspace, _, cx|
            {
                if let Some(editor) = &mut workspace.stack_editor
                {
                    editor.invalidate_review(cx);
                }
            }));
        }
        nominal.read(cx).focus.clone().focus(window, cx);
        Self
        {
            title,
            source,
            nominal,
            reason,
            scope,
            review: None,
            applied: None,
            error: None,
            departure: None,
            return_focus,
            resume_focus: None,
            action_focus: cx.focus_handle().tab_index(6).tab_stop(true),
            stay_focus: cx.focus_handle().tab_index(1).tab_stop(true),
            scroll,
            selection,
            nominal_target,
            scope_targets,
            reason_target,
            _observers: observers,
        }
    }

    /// @brief 조합 중인 문자열은 미완료 입력 상태로 남긴다.
    fn fields(&self, cx: &App) -> Result<Fields>
    {
        let committed = |note: &Entity<Note>|
        {
            note.read(cx).committed_value().map(str::to_owned)
                .ok_or(Error::Conflict("한글 조합을 확정하거나 취소한 뒤 검토하십시오."))
        };
        Ok(Fields
        {
            nominal: committed(&self.nominal)?,
            scope: self.scope.clone(),
            reason: committed(&self.reason)?,
        })
    }

    /// @brief 수량, 범위 또는 변경 사유가 달라지면 이전 검토 결과의 적용을 막는다.
    fn invalidate_review(&mut self, cx: &mut Context<Workspace>)
    {
        if self.applied.is_some()
        {
            return;
        }
        if let Some(review) = &self.review
        {
            if self.fields(cx).as_ref().ok() != Some(&review.fields)
            {
                self.review = None;
            }
        }
        self.error = None;
        cx.notify();
    }

    /// @brief 초기화, 설계 복귀와 본창 종료에 같은 입력 보호 절차를 적용한다.
    fn confirm_departure(&mut self, action: Departure, window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        if self.departure.is_some()
        {
            self.stay_focus.focus(window, cx);
            return true;
        }
        if self.applied.is_some()
        {
            if action == Departure::Window
            {
                self.error = Some("적용한 적층 개정을 저장한 뒤 창을 닫으십시오.".to_owned());
                self.action_focus.focus(window, cx);
                cx.notify();
            }
            return action != Departure::Design;
        }
        let Ok(fields) = self.fields(cx) else
        {
            self.error = Some("한글 입력을 확정하거나 취소한 뒤 다시 시도하세요.".to_owned());
            cx.notify();
            return true;
        };
        if fields == self.source.fields
        {
            return false;
        }
        self.resume_focus = window.focused(cx).filter(|focus|
        {
            focus == &self.reason_target.focus || self.selection.owns(focus)
                || self.scope_targets.iter().any(|target| focus == &target.focus)
        });
        self.departure = Some((action, Uuid::new_v4()));
        self.stay_focus.focus(window, cx);
        cx.notify();
        true
    }
}

impl Workspace
{
    /// @brief 설계 탐색 영역에서 기본 적층 검토로 이동한다.
    pub(super) fn stack_editor_button(&self, cx: &mut Context<Self>) -> Stateful<Div>
    {
        self.physical_entry(super::physical_navigation::Page::Stack, "open-stack-editor",
            Self::open_stack_editor, cx)
    }

    /// @brief 명령 찾기와 탐색 버튼에서 동일한 개정과 열려 있는 편집을 검사한다.
    pub(super) fn open_stack_editor(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.stack_editor.is_some()
        {
            return;
        }
        if self.pane != Pane::Design || self.design_is_editing()
        {
            self.error = Some("설계 화면에서 열린 편집을 마친 뒤 기본 적층을 여십시오.".to_owned());
        }
        else if self.project.head() != self.project.saved_revision()
        {
            self.error = Some("현재 개정을 저장한 뒤 기본 적층을 여십시오.".to_owned());
        }
        else
        {
            match Source::open(&self.project)
            {
                Ok(source) =>
                {
                    self.cancel_board_drag(cx);
                    self.stack_editor = Some(StackEditor::new(source, self.title.clone(), window, cx));
                    self.error = None;
                }
                Err(error) => self.error = Some(error.to_string()),
            }
        }
        cx.notify();
    }

    /// @brief 단면 검토에는 저장 또는 적용 부작용이 없다.
    fn preview_stack(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.stack_editor else
        {
            return;
        };
        if editor.applied.is_some() || editor.departure.is_some()
        {
            return;
        }
        editor.review = None;
        match editor.fields(cx).and_then(|fields| editor.source.review(&self.project, fields))
        {
            Ok(review) =>
            {
                editor.review = Some(review);
                editor.error = None;
                editor.action_focus.focus(window, cx);
            }
            Err(error) =>
            {
                if matches!(error, Error::Schema(_) | Error::Unit(_)) && let Ok(fields) = editor.fields(cx)
                {
                    let input = if fields.needs_reason(&editor.source.fields) { &editor.reason } else { &editor.nominal };
                    input.read(cx).focus.clone().focus(window, cx);
                }
                editor.error = Some(error.to_string());
            }
        }
        cx.notify();
    }

    /// @brief 검토한 명령을 한 번 적용한다. 화면 갱신이 실패해도 다시 적용하지 않는다.
    fn apply_stack(&mut self, command: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.stack_editor else
        {
            return;
        };
        let Some(review) = editor.review.as_ref().filter(|review| review.command == command) else
        {
            return;
        };
        if editor.applied.is_some() || editor.departure.is_some()
        {
            return;
        }
        match editor.fields(cx).and_then(|fields| review.apply(&mut self.project, &fields))
        {
            Ok(revision) =>
            {
                editor.applied = Some(revision);
                editor.error = None;
                editor.action_focus.focus(window, cx);
                if let Err(error) = self.sync_design(false)
                {
                    if let Some(editor) = &mut self.stack_editor
                    {
                        editor.error = Some(error.to_string());
                    }
                }
            }
            Err(error) => editor.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 저장 명령으로 미검토 입력을 적용하거나 다른 개정을 함께 저장하지 않는다.
    fn save_stack(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.stack_editor else
        {
            return;
        };
        if editor.departure.is_some()
        {
            return;
        }
        match editor.applied
        {
            None => editor.error = Some("단면을 검토하고 변경을 적용한 뒤 저장하십시오.".to_owned()),
            Some(revision) if revision != self.project.head() =>
            {
                editor.error = Some("적용 이후 개정이 바뀌었습니다. 설계로 돌아가 현재 개정을 확인하십시오.".to_owned());
            }
            Some(_) =>
            {
                match self.finish_edit()
                {
                    Ok(()) => self.finish_stack(window, cx),
                    Err(error) =>
                    {
                        if let Some(editor) = &mut self.stack_editor
                        {
                            editor.error = Some(error.to_string());
                        }
                    }
                }
            }
        }
        cx.notify();
    }

    /// @brief 본창을 닫기 전에 입력과 적용된 개정을 보호한다.
    pub(super) fn block_stack_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        self.stack_editor.as_mut().is_some_and(|editor| editor.confirm_departure(Departure::Window, window, cx))
    }

    /// @brief 입력을 변경하지 않았거나 이미 적용한 개정은 설계로 곧바로 돌아간다.
    fn close_stack(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.stack_editor.as_mut().is_some_and(|editor| !editor.confirm_departure(Departure::Design, window, cx))
        {
            self.finish_stack(window, cx);
        }
    }

    /// @brief 입력을 버리기로 확인한 동작만 재개한다.
    fn discard_stack(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some((action, _)) = self.stack_editor.as_mut()
            .and_then(|editor| editor.departure.take_if(|(_, request)| *request == id)) else
        {
            return;
        };
        if action == Departure::Reset
        {
            self.reset_stack(window, cx);
            return;
        }
        self.finish_stack(window, cx);
        if action == Departure::Window && self.prepare_window_close(window, cx)
        {
            window.remove_window();
        }
    }

    /// @brief 편집기를 열기 직전의 초점과 설계 선택을 유지한다.
    fn finish_stack(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(focus) = self.stack_editor.take().and_then(|editor| editor.return_focus)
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
