//! @brief 설치 환경의 선택과 편집, 검토, 적용 및 저장을 각각 별도 동작으로 처리한다.

use super::{Pane, Workspace, control, label, named_control, section_title};
use crate::board_scene::Drawing;
use draft::Draft;
use gpui::{Context, Div, FocusHandle, ScrollHandle, SharedString, Stateful, Window};
use model::{Review, Source};
use std::rc::Rc;
use uuid::Uuid;

mod candidate;
mod comparison;
mod departure;
mod details;
mod draft;
mod feedback;
mod model;
mod validation;
mod view;

#[cfg(test)]
mod tests;

/// @brief 설치 조건과 활성 시나리오 요약에서 사용자가 직접 적은 미정 표기를 구별한다.
pub(super) fn condition_text(value: &str) -> String
{
    match value
    {
        "" => "미정".to_owned(),
        "미정" => "“미정” (직접 입력)".to_owned(),
        _ => value.to_owned(),
    }
}

/// @brief 편집 대상 시나리오와 저장된 기판을 닫을 때까지 같은 개정에 고정한다.
pub(super) struct InstallationEditor
{
    title: SharedString,
    drawing: Rc<Drawing>,
    source: Source,
    draft: Draft,
    review: Option<Review>,
    applied: Option<Uuid>,
    error: Option<String>,
    recheck: Option<&'static str>,
    resume: Option<&'static str>,
    departure: Option<(departure::Departure, Uuid)>,
    return_focus: Option<FocusHandle>,
    from_scenario: bool,
    action_focus: FocusHandle,
    stay_focus: FocusHandle,
    scroll: ScrollHandle,
}

impl InstallationEditor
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

    /// @brief 선택한 설치 조건만 입력기에 복사한다. 기판 도형은 기존 작업 영역의 원본을 공유한다.
    fn new(source: Source, workspace: &Workspace, return_focus: Option<FocusHandle>, from_scenario: bool,
        window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let scroll = ScrollHandle::new();
        let draft = Draft::new(&source, &scroll, window, cx);
        draft.focus("name", window, cx);
        Self
        {
            title: workspace.title.clone(),
            drawing: workspace.drawing.clone(),
            source,
            draft,
            review: None,
            applied: None,
            error: None,
            recheck: None,
            resume: None,
            departure: None,
            return_focus,
            from_scenario,
            action_focus: cx.focus_handle().tab_index(40).tab_stop(true),
            stay_focus: cx.focus_handle().tab_index(1).tab_stop(true),
            scroll,
        }
    }
}

impl Workspace
{
    /// @brief 설계 탐색과 명령 찾기에서 같은 설치 조건 편집기로 진입한다.
    pub(super) fn installation_editor_button(&self, cx: &mut Context<Self>) -> Stateful<Div>
    {
        self.physical_entry(super::physical_navigation::Page::Installation, "open-installation-editor",
            Self::open_installation_editor, cx)
    }

    /// @brief 저장된 개정이 있고 다른 설계 편집이 없을 때만 시나리오를 조회한다.
    pub(super) fn open_installation_editor(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.installation_editor.is_some()
        {
            return;
        }
        if self.pane != Pane::Design || self.design_is_editing()
        {
            self.error = Some("설계 화면에서 열린 편집을 마친 뒤 설치 조건을 여십시오.".to_owned());
        }
        else if self.project.head() != self.project.saved_revision()
        {
            self.error = Some("현재 개정을 저장한 뒤 설치 조건을 여십시오.".to_owned());
        }
        else
        {
            self.load_installation(None, window, cx);
            return;
        }
        cx.notify();
    }

    /// @brief 선택과 초기화에 같은 원본을 사용하며 실패하면 기존 입력과 초점을 유지한다.
    fn load_installation(&mut self, selected: Option<Uuid>, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.installation_editor.as_ref().is_some_and(|editor| editor.applied.is_some())
        {
            return;
        }
        match Source::open(&self.project, selected)
        {
            Ok(source) =>
            {
                let focus = self.installation_editor.as_ref()
                    .map_or_else(|| window.focused(cx), |editor| editor.return_focus.clone());
                let from_scenario = self.installation_editor.as_ref().is_some_and(InstallationEditor::from_scenario);
                self.cancel_board_drag(cx);
                self.installation_editor = Some(InstallationEditor::new(source, self, focus, from_scenario, window, cx));
                self.error = None;
            }
            Err(error) =>
            {
                if let Some(editor) = &mut self.installation_editor
                {
                    editor.error = Some(error.to_string());
                }
                else if selected.is_none() && self.project.desktop_physical_setup(
                    self.project.saved_revision(), "scenario", None, false,
                ).is_ok_and(|report| report["records"]["scenario"].as_array().is_some_and(Vec::is_empty))
                {
                    let origin = super::scenario_editor::Origin::Installation;
                    self.error = self.open_first_scenario(origin, window, cx).err().map(|error| error.to_string());
                }
                else
                {
                    self.error = Some(error.to_string());
                }
            }
        }
        cx.notify();
    }

    /// @brief 조합을 마친 입력만 검토하고 현재 개정·저장 개정은 그대로 둔다.
    fn preview_installation(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.installation_editor else
        {
            return;
        };
        if editor.review.is_some() || editor.departure.is_some()
        {
            return;
        }
        match editor.draft.current(cx).and_then(|fields| editor.source.review(&self.project, fields))
        {
            Ok(review) =>
            {
                editor.review = Some(review);
                editor.error = None;
                editor.recheck = None;
                editor.scroll.set_offset(Default::default());
                editor.action_focus.focus(window, cx);
            }
            Err(error) => editor.report_input_error(error, window, cx),
        }
        cx.notify();
    }

    /// @brief 검토한 시나리오 한 건만 변경한다. 화면 갱신 오류가 나도 중복 적용하지 않는다.
    fn apply_installation(&mut self, command: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.installation_editor else
        {
            return;
        };
        let Some(review) = &editor.review else
        {
            return;
        };
        if review.command != command || editor.applied.is_some() || editor.departure.is_some()
        {
            return;
        }
        match editor.draft.current(cx).and_then(|fields| review.apply(&mut self.project, &fields))
        {
            Ok(revision) =>
            {
                editor.applied = Some(revision);
                editor.error = None;
                editor.action_focus.focus(window, cx);
                if let Err(error) = self.sync_design(false)
                    && let Some(editor) = &mut self.installation_editor
                {
                    editor.error = Some(error.to_string());
                }
            }
            Err(error) => editor.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 초안은 저장할 수 없으며 적용이 끝난 개정만 명시적으로 저장한다.
    fn save_installation(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.installation_editor else
        {
            return;
        };
        if editor.departure.is_some()
        {
            return;
        }
        match editor.applied
        {
            None => editor.error = Some("설치 조건을 검토하고 적용한 뒤 저장하십시오.".to_owned()),
            Some(revision) if self.project.head() != revision =>
            {
                editor.error = Some("적용한 개정이 바뀌었습니다. 설계에서 현재 개정을 확인하십시오.".to_owned());
            }
            Some(_) =>
            {
                match self.finish_edit()
                {
                    Ok(()) => self.finish_installation(window, cx),
                    Err(error) =>
                    {
                        if let Some(editor) = &mut self.installation_editor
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
