//! @brief 표면층과 직사각형 개구를 검토하고 적용 개정의 실제 원본을 다시 읽는다.

use super::{Pane, Workspace, control, label, named_control, section_title};
use draft::Draft;
use gpui::{Context, Div, FocusHandle, ScrollHandle, SharedString, Stateful, Window};
use model::{Review, Source, rows, text};
use serde_json::Value;
use tracewave_core::{Error, MoveReceipt};
use uuid::Uuid;

mod departure;
mod draft;
mod form;
mod model;
mod opening_preview;
mod review;
mod view;

#[cfg(test)]
mod tests;

/// @brief 미적용 편집과 적용 영수증, 실제 적용 후 재조회한 단면을 따로 관리한다.
pub(super) struct SurfaceEditor
{
    title: SharedString,
    source: Source,
    draft: Draft,
    review: Option<Review>,
    applied: Option<MoveReceipt>,
    published: Option<Value>,
    error: Option<String>,
    departure: Option<departure::Departure>,
    return_focus: Option<FocusHandle>,
    resume_focus: Option<FocusHandle>,
    action_focus: FocusHandle,
    stay_focus: FocusHandle,
    scroll: ScrollHandle,
}

impl SurfaceEditor
{
    /// @brief 검토 중인 입력이나 미저장 개정이 있으면 현재 화면을 유지한다.
    pub(super) fn prepare_switch(&mut self, cx: &mut Context<Workspace>) -> bool
    {
        if self.departure.is_some()
        {
            return false;
        }
        let unchanged = self.draft.current(cx).as_ref().ok() == Some(&self.source.fields);
        super::physical_navigation::can_leave(unchanged, self.review.is_some(), self.applied.is_some(),
            &mut self.error, cx)
    }

    /// @brief 설정 화면을 여러 번 옮겨도 처음 진입한 설계 도구로 초점을 되돌린다.
    pub(super) fn into_origin(self) -> Option<FocusHandle>
    {
        self.return_focus
    }

    /// @brief 선택한 레코드 하나의 원본과 편집기를 만든다.
    fn new(source: Source, title: SharedString, return_focus: Option<FocusHandle>,
        window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let scroll = ScrollHandle::new();
        let draft = Draft::new(&source.report, &source.fields, &scroll, window, cx);
        let editor = Self
        {
            title,
            source,
            draft,
            review: None,
            applied: None,
            published: None,
            error: None,
            departure: None,
            return_focus,
            resume_focus: None,
            action_focus: cx.focus_handle().tab_index(150).tab_stop(true),
            stay_focus: cx.focus_handle().tab_index(1).tab_stop(true),
            scroll,
        };
        editor.focus_input(window, cx);
        editor
    }

    /// @brief 이름 입력에 초점을 두고 조합 상태는 공통 입력기에 맡긴다.
    fn focus_input(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if let Some(input) = self.draft.notes.get("name")
        {
            input.focus(window, cx);
        }
    }

    /// @brief 입력이 달라지면 검토를 해제하고 계산 전의 원본 상태를 표시한다.
    fn invalidate(&mut self, cx: &mut Context<Workspace>)
    {
        if self.applied.is_some()
        {
            return;
        }
        if let Some(review) = &self.review
            && self.draft.current(cx).as_ref().ok() != Some(&review.fields)
        {
            self.review = None;
        }
        self.error = None;
        cx.notify();
    }

    /// @brief 단면과 포함 상태는 원본, 미리보기, 실제 개정 순으로 구별한다.
    fn report(&self) -> &Value
    {
        if self.applied.is_some()
        {
            return self.published.as_ref().unwrap_or(&Value::Null);
        }
        self.review.as_ref().map_or(&self.source.report, |review| &review.report)
    }
}

impl Workspace
{
    /// @brief 설계 탐색에서 선택할 표면층 편집 진입점이다.
    pub(super) fn surface_editor_button(&self, cx: &mut Context<Self>) -> Stateful<Div>
    {
        self.physical_entry(super::physical_navigation::Page::Surface, "open-surface-editor",
            Self::open_surface_editor, cx)
    }

    /// @brief 저장된 기판에서 기존 표면층 또는 신규 입력 양식을 연다.
    pub(super) fn open_surface_editor(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.surface_editor.is_some()
        {
            return;
        }
        if self.pane != Pane::Design || self.design_is_editing()
        {
            self.error = Some("설계 화면에서 열린 편집을 마친 뒤 표면층을 여십시오.".to_owned());
        }
        else if self.project.head() != self.project.saved_revision()
        {
            self.error = Some("현재 개정을 먼저 저장하십시오.".to_owned());
        }
        else
        {
            match Source::first(&self.project)
            {
                Ok(source) =>
                {
                    self.cancel_board_drag(cx);
                    self.surface_editor = Some(SurfaceEditor::new(
                        source, self.title.clone(), window.focused(cx), window, cx));
                    self.error = None;
                }
                Err(error) => self.error = Some(error.to_string()),
            }
        }
        cx.notify();
    }

    /// @brief 입력을 버리기로 확인했거나 현재 값에 변경이 없을 때만 레코드를 교체한다.
    fn load_surface(&mut self, id: Option<Uuid>, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.surface_editor else
        {
            return;
        };
        if editor.applied.is_some()
        {
            return;
        }
        match Source::open(&self.project, id)
        {
            Ok(source) =>
            {
                let focus = editor.return_focus.clone();
                *editor = SurfaceEditor::new(source, self.title.clone(), focus, window, cx);
            }
            Err(error) => editor.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 입력값을 코어에 검토만 요청한다. 삭제도 같은 검토와 적용 절차를 거친다.
    fn preview_surface(&mut self, remove: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.surface_editor else
        {
            return;
        };
        if editor.applied.is_some() || editor.departure.is_some()
        {
            return;
        }
        editor.review = None;
        match editor.draft.current(cx).and_then(|fields| editor.source.review(&self.project, fields, remove))
        {
            Ok(review) =>
            {
                editor.review = Some(review);
                editor.error = None;
                editor.scroll.set_offset(Default::default());
                editor.action_focus.focus(window, cx);
            }
            Err(error) =>
            {
                if !remove && let Ok(fields) = editor.draft.current(cx)
                    && let Some(index) = fields.invalid_opening()
                    && let Some(input) = editor.draft.openings.get(index)
                {
                    input.focus(window, cx);
                }
                editor.error = Some(error.to_string());
            }
        }
        cx.notify();
    }

    /// @brief 미리보기의 임시 ID를 버리고 영수증에서 실제 레코드를 다시 찾는다.
    fn apply_surface(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.surface_editor else
        {
            return;
        };
        let Some(review) = &editor.review else
        {
            return;
        };
        if editor.applied.is_some() || editor.departure.is_some()
        {
            return;
        }
        let applied = editor.draft.current(cx).and_then(|fields| review.apply(&mut self.project, &fields));
        match applied
        {
            Ok(receipt) =>
            {
                let revision = receipt.new_revision;
                let record = receipt.changed_ids.first().copied();
                editor.applied = Some(receipt);
                editor.scroll.set_offset(Default::default());
                editor.action_focus.focus(window, cx);
                let selected = if review.remove
                {
                    Ok(None)
                }
                else
                {
                    record.map(Some).ok_or(Error::Integrity("표면층 영수증에 변경 ID가 없습니다."))
                };
                let report = selected.and_then(|id| self.project.desktop_physical_setup(revision, "surface", id, false));
                editor.error = match report
                {
                    Ok(report) =>
                    {
                        editor.published = Some(report);
                        None
                    }
                    Err(error) => Some(error.to_string()),
                };
                if let Err(error) = self.sync_design(false)
                    && let Some(editor) = &mut self.surface_editor
                {
                    editor.error = Some(error.to_string());
                }
            }
            Err(error) => editor.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 명시적으로 적용한 개정만 저장하고 실패한 경우에는 영수증을 유지한다.
    fn save_surface(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.surface_editor else
        {
            return;
        };
        if editor.departure.is_some()
        {
            return;
        }
        match &editor.applied
        {
            None => editor.error = Some("표면층을 검토하고 적용한 뒤 저장하십시오.".to_owned()),
            Some(receipt) if receipt.new_revision != self.project.head() =>
            {
                editor.error = Some("적용 후 개정이 바뀌었습니다. 설계에서 현재 개정을 확인하십시오.".to_owned());
            }
            Some(_) =>
            {
                match self.finish_edit()
                {
                    Ok(()) => self.finish_surface(window, cx),
                    Err(error) =>
                    {
                        if let Some(editor) = &mut self.surface_editor
                        {
                            editor.error = Some(error.to_string());
                        }
                    }
                }
            }
        }
        cx.notify();
    }
}
