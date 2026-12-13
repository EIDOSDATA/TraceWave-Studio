//! @brief Windows 시작 화면에서 사용자 이름과 위치로 빈 프로젝트를 만든다.

use gpui::{ClickEvent, Context, Div, Entity, FocusHandle, Role, ScrollHandle, Window, div, prelude::*, px, rgb};
use std::path::PathBuf;
use tracewave_core::{LengthDisplayUnit, Project};

use crate::{Studio, note::Note, workspace::{control, label, named_control}};

mod layout;
mod location;

#[cfg(test)]
mod tests;

pub(super) struct NewProject
{
    name: Entity<Note>,
    folder_name: Entity<Note>,
    folder_button: FocusHandle,
    parent: Option<PathBuf>,
    length_unit: LengthDisplayUnit,
    publishing: bool,
    scroll: ScrollHandle,
    unit_focus: [FocusHandle; 3],
}

impl NewProject
{
    /// @brief 1회 생성 요청마다 새 메모와 초점 핸들을 연결한다.
    fn new(window: &mut Window, cx: &mut Context<Studio>) -> Self
    {
        let name = cx.new(|cx| Note::new("new-project-name", "프로젝트 이름", cx).with_tab_index(5));
        let folder_name = cx.new(|cx| Note::new("new-project-folder-name", "폴더 이름 (비우면 프로젝트 이름)", cx)
            .with_tab_index(7));
        let scroll = ScrollHandle::new();
        let folder_button = cx.focus_handle().tab_index(6).tab_stop(true);
        let unit_focus = std::array::from_fn(|index| cx.focus_handle().tab_index(8 + index as isize).tab_stop(true));
        for field in [&name, &folder_name]
        {
            cx.observe(field, |_, _, cx| cx.notify()).detach();
        }
        let name_focus = name.read(cx).focus.clone();
        let folder_focus = folder_name.read(cx).focus.clone();
        for (index, focus) in [&name_focus, &folder_button, &folder_focus].into_iter().enumerate()
            .chain(unit_focus.iter().map(|focus| (3, focus)))
        {
            let handle = scroll.clone();
            cx.on_focus(focus, window, move |_, _, cx|
            {
                handle.scroll_to_item(index);
                cx.notify();
            }).detach();
        }
        Self {
            name, folder_name, folder_button, scroll, unit_focus, parent: None,
            length_unit: LengthDisplayUnit::default(), publishing: false,
        }
    }

    /// @brief 선택한 상위 폴더를 표시하고 취소나 오류일 때는 폴더 단추로 돌아간다.
    pub(super) fn finish_folder_selection(&mut self, chosen: Result<Option<PathBuf>, String>,
        window: &mut Window, cx: &mut Context<Studio>) -> Option<String>
    {
        match chosen
        {
            Ok(Some(parent)) =>
            {
                self.parent = Some(parent);
                self.folder_name.read(cx).focus.clone().focus(window, cx);
                None
            }
            Ok(None) =>
            {
                self.folder_button.focus(window, cx);
                None
            }
            Err(error) =>
            {
                self.folder_button.focus(window, cx);
                Some(error)
            }
        }
    }

    /// @brief 임시 프로젝트가 게시되는 짧은 동안에만 창 종료를 보류한다.
    pub(super) fn publishing(&self) -> bool
    {
        self.publishing
    }

    /// @brief 입력 중인 한글의 조합이 남아 있으면 Esc를 양식 닫기에 사용하지 않는다.
    fn composing(&self, cx: &Context<Studio>) -> bool
    {
        self.name.read(cx).committed_value().is_none() || self.folder_name.read(cx).committed_value().is_none()
    }
}

impl Studio
{
    /// @brief 이름 입력에 바로 초점을 두고 새 프로젝트의 입력을 시작한다.
    pub(super) fn begin_new_project(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.choosing_project || self.workspace.is_some() || self.new_project.is_some() || self.recovery.is_some()
        {
            return;
        }
        let draft = NewProject::new(window, cx);
        draft.name.read(cx).focus.clone().focus(window, cx);
        self.new_project = Some(draft);
        self.error = None;
        cx.notify();
    }

    /// @brief 단추와 Esc 취소는 생성 직전까지 같은 시작 명령으로 돌아간다.
    fn cancel_new_project(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.choosing_project || self.new_project.as_ref().is_none_or(|draft| draft.publishing)
        {
            return;
        }
        self.new_project = None;
        self.error = None;
        self.new_project_button.focus(window, cx);
        cx.notify();
    }

    /// @brief 현재 입력만 접수하고 Rust의 원자 저장이 끝난 뒤 저장 개정을 연다.
    fn create_new_project(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(draft) = self.new_project.as_mut().filter(|draft| !draft.publishing && !self.choosing_project) else
        {
            return;
        };
        let name = draft.name.read(cx).committed_value();
        let folder = draft.folder_name.read(cx).committed_value();
        let (Some(name), Some(folder)) = (name, folder) else
        {
            self.error = Some("한글 조합을 확정하거나 취소한 뒤 만드십시오.".to_owned());
            cx.notify();
            return;
        };
        if name.trim().is_empty()
        {
            draft.name.read(cx).focus.clone().focus(window, cx);
            self.error = Some("프로젝트 이름을 입력하십시오.".to_owned());
            cx.notify();
            return;
        }
        if name.chars().count() > 256 || name.contains('\0')
        {
            draft.name.read(cx).focus.clone().focus(window, cx);
            self.error = Some("프로젝트 이름을 1~256자로 입력하세요. (E_SCHEMA)".to_owned());
            cx.notify();
            return;
        }
        let Some(parent) = draft.parent.clone() else
        {
            draft.folder_button.focus(window, cx);
            self.error = Some("프로젝트의 저장 위치를 선택하십시오.".to_owned());
            cx.notify();
            return;
        };
        let folder = location::folder_name(name, folder).to_owned();
        let name = name.to_owned();
        let length_unit = draft.length_unit;
        self.error = None;
        draft.publishing = true;
        cx.spawn_in(window, async move |entity, cx|
        {
            let result = cx.background_executor().spawn(async move
            {
                Project::create_desktop_blank(&parent, &folder, &name, length_unit)
            }).await;
            let _ = cx.update(|window, cx|
            {
                let _ = entity.update(cx, |studio, cx| studio.finish_new_project(result, window, cx));
            });
        }).detach();
        cx.notify();
    }

    /// @brief 저장 후 열기에 실패해도 이미 만든 프로젝트를 중복으로 생성하지 않는다.
    fn finish_new_project(&mut self, result: tracewave_core::Result<PathBuf>, window: &mut Window, cx: &mut Context<Self>)
    {
        match result
        {
            Ok(path) =>
            {
                self.new_project = None;
                if let Err(error) = self.open_selected_project(&path, window, cx)
                {
                    self.error = Some(format!("프로젝트를 저장했습니다. {error}"));
                    self.project_button.focus(window, cx);
                }
            }
            Err(error) =>
            {
                if let Some(draft) = &mut self.new_project
                {
                    draft.publishing = false;
                    draft.folder_name.read(cx).focus.clone().focus(window, cx);
                }
                self.error = Some(location::creation_error(&error));
            }
        }
        cx.notify();
    }
}
