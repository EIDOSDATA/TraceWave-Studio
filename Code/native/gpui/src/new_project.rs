//! @brief Windows 시작 화면에서 사용자 이름과 위치로 빈 프로젝트를 만든다.

use gpui::{ClickEvent, Context, Div, Entity, FocusHandle, Role, Window, div, prelude::*, rgb};
use std::path::PathBuf;
use tracewave_core::{LengthDisplayUnit, Project};

use crate::{Studio, heading, note::Note, workspace::{control, label, named_control}};

pub(super) struct NewProject
{
    name: Entity<Note>,
    folder_name: Entity<Note>,
    folder_button: FocusHandle,
    parent: Option<PathBuf>,
    length_unit: LengthDisplayUnit,
    publishing: bool,
}

impl NewProject
{
    fn new(cx: &mut Context<Studio>) -> Self
    {
        let name = cx.new(|cx| Note::new("new-project-name", "프로젝트 이름", cx).with_tab_index(5));
        let folder_name = cx.new(|cx| Note::new("new-project-folder-name", "폴더 이름 (비우면 프로젝트 이름)", cx)
            .with_tab_index(7));
        Self { name, folder_name, folder_button: cx.focus_handle().tab_index(6).tab_stop(true),
            parent: None, length_unit: LengthDisplayUnit::default(), publishing: false }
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

    /// @brief 생성에 필요한 이름과 상위 경로만 표시하고 게시 중에는 접수를 반복하지 않는다.
    pub(super) fn render(&self, cx: &mut Context<Studio>) -> Div
    {
        let panel = div().w_full().flex().flex_col().gap_2().p_3().border_1().border_color(rgb(0xd0d8e3))
            .child(heading("startup-new-project", "새 프로젝트".into()));
        if self.publishing
        {
            return panel.child(div().id("creating-project").role(Role::Status)
                .aria_label("빈 프로젝트 저장 중").child("빈 프로젝트 저장 중"));
        }
        let location = self.parent.as_ref().map_or_else(|| "저장 위치를 선택하십시오.".to_owned(),
            |parent| format!("저장 위치 {}", parent.display()));
        panel.child(self.name.clone())
            .child(label("new-project-parent", location))
            .child(div().child(control("new-project-choose-parent", "폴더 선택", 6).track_focus(&self.folder_button)
                .on_click(cx.listener(Studio::choose_project))))
            .child(self.folder_name.clone())
            .child(div().id("new-project-length-unit").accessibility_id("new-project-length-unit").role(Role::Group)
                .aria_label("표시 길이 단위").flex().flex_wrap().items_center().gap_2()
                .child("표시 길이 단위")
                .children(LengthDisplayUnit::CHOICES.into_iter().enumerate().map(|(index, unit)| {
                    let symbol = unit.symbol();
                    let selected = self.length_unit == unit;
                    named_control(format!("new-project-unit-{symbol}"), symbol, 8 + index as isize)
                        .aria_selected(selected).when(selected, |button| button.bg(rgb(0xdceaf8)))
                        .on_click(cx.listener(move |studio, _, _, cx| {
                            if let Some(draft) = &mut studio.new_project
                            {
                                draft.length_unit = unit;
                                cx.notify();
                            }
                        }))
                })))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("create-new-project", "프로젝트 만들기", 11)
                    .on_click(cx.listener(Studio::create_new_project)))
                .child(control("cancel-new-project", "취소", 12)
                    .on_click(cx.listener(Studio::cancel_new_project))))
    }
}

impl Studio
{
    /// @brief 이름 입력에 바로 초점을 두고 새 프로젝트의 입력을 시작한다.
    pub(super) fn begin_new_project(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.choosing_project || self.workspace.is_some()
        {
            return;
        }
        let draft = NewProject::new(cx);
        draft.name.read(cx).focus.clone().focus(window, cx);
        self.new_project = Some(draft);
        self.error = None;
        cx.notify();
    }

    fn cancel_new_project(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.choosing_project || self.new_project.as_ref().is_some_and(|draft| draft.publishing)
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
        let Some(parent) = draft.parent.clone() else
        {
            draft.folder_button.focus(window, cx);
            self.error = Some("프로젝트의 저장 위치를 선택하십시오.".to_owned());
            cx.notify();
            return;
        };
        let folder = if folder.is_empty() { name.to_owned() } else { folder.to_owned() };
        let name = name.to_owned();
        let length_unit = draft.length_unit;
        self.error = None;
        draft.publishing = true;
        cx.spawn_in(window, async move |entity, cx| {
            let result = cx.background_executor().spawn(async move {
                Project::create_desktop_blank(&parent, &folder, &name, length_unit)
            }).await;
            let _ = cx.update(|window, cx| {
                let _ = entity.update(cx, |studio, cx| studio.finish_new_project(result, window, cx));
            });
        }).detach();
        cx.notify();
    }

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
                self.error = Some(error.to_string());
            }
        }
        cx.notify();
    }
}
