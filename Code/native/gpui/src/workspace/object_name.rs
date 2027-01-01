//! @brief 선택한 기판 또는 도체의 표시 이름을 고유 ID와 함께 편집한다.

use super::{Workspace, control, label, section_title};
use crate::note::Note;
use gpui::{Context, Div, Entity, FocusHandle, KeyDownEvent, Pixels, Point, Role, Stateful, Window, div, prelude::*, rgb};
use tracewave_core::{Error, Result};
use uuid::Uuid;

mod context;
mod departure;
mod feedback;
mod identity;
mod list;
pub(super) mod menu;
mod pending;
#[cfg(test)]
mod tests;
pub(super) use list::NameList;
pub(super) use pending::PendingName;

const KINDS: [(&str, &str); 8] = [
    ("project", "프로젝트"), ("board", "기판"), ("parameter", "매개변수"), ("material", "재료"),
    ("layer", "적층"), ("net", "네트"), ("port", "포트"), ("geometry", "도체"),
];

fn object_kind(key: &str) -> Option<(&'static str, &'static str)>
{
    KINDS.into_iter().find(|(kind, _)| *kind == key)
}

/// @brief 교정 중에는 입력과 함께 노출하고 이미 적용한 뒤에는 읽기 전용 값 아래에 표시한다.
fn name_error(message: &str) -> Stateful<Div>
{
    div().id("object-name-error").accessibility_id("object-name-error")
        .role(Role::Alert).aria_label(message.to_owned()).text_sm().text_color(rgb(0x942b1b))
        .bg(rgb(0xffeeee)).border_l_2().border_color(rgb(0x942b1b)).px_2().py_1().child(message.to_owned())
}

/// @brief 탐색 행의 초점과 도면 선택은 다를 수 있으므로 취소 시 따로 복원한다.
struct NavigationReturn
{
    selection: Option<Uuid>,
}

pub(super) struct NameEdit
{
    revision: Uuid,
    command: Uuid,
    id: Uuid,
    kind: &'static str,
    label: String,
    geometry: Option<String>,
    show_id: bool,
    identity: identity::Controls,
    return_offset: Point<Pixels>,
    navigation: Option<NavigationReturn>,
    temporary: bool,
    name: Entity<Note>,
    feedback: feedback::Feedback,
    return_focus: FocusHandle,
    apply_focus: FocusHandle,
    applied: bool,
}

impl NameEdit
{
    /// @brief 표시 이름의 초안 원문은 노출하지 않고 입력의 이름만 안내한다.
    pub(super) fn command_origin(&self, focus: &FocusHandle, cx: &gpui::App) -> Option<gpui::SharedString>
    {
        self.name.read(cx).origin_label(focus)
    }

    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let name = self.name.read(cx);
        let committed = name.committed_value().is_some();
        let error = error.or_else(|| self.name_issue(cx));
        let input_focus = name.focus.clone();
        let applied_name = self.applied.then(|| name.value().to_owned());
        let kind = object_kind(self.kind).map_or("객체", |(_, label)| label);
        let command = self.command;
        div().id(format!("object-name-editor-{command}")).accessibility_id("object-name-editor").role(Role::Group).aria_label("이름 바꾸기")
            .w_full().min_w_0().flex().flex_col().gap_2().border_1().border_color(rgb(0xd0d8e3)).p_3()
            .child(section_title("이름 바꾸기"))
            .child(label("object-name-target", format!("{kind} · {}", self.label)))
            .when_some(self.geometry.clone(), |panel, text| panel.child(label("object-name-context", text)))
            .when(self.temporary, |panel| panel.child(label("object-name-temporary", "이름 미지정 · 임시 표시".to_owned())))
            .when(!self.applied, |panel| panel.child(super::compact_design::tracked_input(&self.name, cx)
                .when_some(error, |field, message| field.flex().flex_col().gap_2().child(name_error(message)))))
            .when_some(applied_name, |panel, value| panel.child(label("object-name-value", value))
                .child(label("object-name-read-only", "이름은 적용되었습니다. 새로 편집하려면 먼저 개정을 확인하고 저장하십시오.".to_owned()))
                .when_some(error, |panel, message| panel.child(name_error(message))))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("object-name-apply", if self.applied { "적용한 이름 다시 확인" } else { "이름 변경" }, 51)
                    .track_focus(&self.apply_focus)
                    .on_click(cx.listener(move |view, _, window, cx| view.apply_object_name(command, window, cx))))
                .when(!self.applied, |actions| actions.child(control("object-name-cancel", "취소", 52)
                    .on_click(cx.listener(move |view, _, window, cx| view.cancel_object_name(command, window, cx))))))
            .when(!self.applied, |panel| panel.child(label("object-name-keys", "Enter 적용 · Esc 취소".to_owned())))
            .child(label("object-name-preservation", "표시 이름만 바뀝니다. 형상, 수식 연결과 과거 결과는 유지됩니다.".to_owned())
                .bg(rgb(0xeaf3ff)).p_2())
            .child(self.identity_controls(cx))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                if committed && event.keystroke.key == "escape"
                {
                    view.cancel_object_name(command, window, cx);
                    cx.stop_propagation();
                }
                else if committed && event.keystroke.key == "enter" && input_focus.is_focused(window)
                {
                    view.apply_object_name(command, window, cx);
                    cx.stop_propagation();
                }
            }))
    }
}

impl Workspace
{
    /// @brief 현재 쪽의 실제 도형 행에서만 이름 입력을 열고 취소에 필요한 선택과 위치를 보관한다.
    pub(super) fn rename_navigation_row(&mut self, id: Uuid, focus: FocusHandle, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.design_is_editing() || !self.drawing.shows_entity(id, &self.visibility)
        {
            return;
        }
        let navigation = NavigationReturn { selection: self.selected };
        self.open_object_name("geometry", Some(id), focus, window, cx);
        if let Some(editor) = &mut self.object_name
        {
            editor.navigation = Some(navigation);
            self.selected = Some(id);
        }
    }

    pub(super) fn name_button(&self, geometry: Option<Uuid>, focus: &FocusHandle, cx: &mut Context<Self>) -> Stateful<Div>
    {
        let (id, title, order) = if geometry.is_some()
        {
            ("rename-conductor", "도체 이름 변경", 45)
        }
        else
        {
            ("rename-board", "기판 이름 변경", 44)
        };
        let mouse_focus = focus.clone();
        let key_focus = focus.clone();
        let key = crate::preferences::ShortcutCommand::Rename.shortcut(crate::preferences::current(cx).shortcuts);
        crate::tool_icons::hint(control(id, title, order), title, "이 단추에 초점이 있을 때 이름 편집을 엽니다.", Some(key))
            .track_focus(focus)
            .on_click(cx.listener(move |view, _, window, cx| view.open_object_name(if geometry.is_some() { "geometry" } else { "board" }, geometry, mouse_focus.clone(), window, cx)))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                if crate::preferences::ShortcutCommand::Rename.matches(crate::preferences::current(cx).shortcuts, &event.keystroke)
                {
                    view.open_object_name(if geometry.is_some() { "geometry" } else { "board" }, geometry, key_focus.clone(), window, cx);
                    cx.stop_propagation();
                }
            }))
    }

    /// @brief 현재 개정에 있는 원래 이름과 진입점을 보존한 채 입력을 연다.
    pub(super) fn open_object_name(&mut self, kind: &'static str, selected: Option<Uuid>, return_focus: FocusHandle,
        window: &mut Window, cx: &mut Context<Self>)
    {
        if self.design_is_editing()
        {
            return;
        }
        if self.project.head() != self.project.saved_revision()
        {
            self.error = Some("적용한 개정을 저장한 뒤 이름을 변경하십시오.".to_owned());
            cx.notify();
            return;
        }
        self.cancel_board_drag(cx);
        let revision = self.project.head();
        let result = (|| -> Result<NameEdit> {
            let (response, check) = self.project.desktop_rename_input(revision, kind, selected)?;
            let id = response["id"].as_str().and_then(|id| Uuid::parse_str(id).ok())
                .ok_or(Error::Integrity("이름을 변경할 객체의 ID가 없습니다."))?;
            let label = response["label"].as_str().ok_or(Error::Integrity("객체의 표시 이름이 없습니다."))?.to_owned();
            let geometry = if kind == "geometry"
            {
                Some(context::geometry_context(&self.project, revision, id)?)
            }
            else
            {
                None
            };
            let name = cx.new(|cx| Note::new("object-name-value", "새 표시 이름", cx)
                .with_value(label.clone()).select_initial_value().with_tab_index(50));
            let feedback = feedback::Feedback::new(check, &name, cx);
            Ok(NameEdit { revision, command: Uuid::new_v4(), id, kind, geometry, show_id: false, navigation: None,
                identity: identity::Controls::new(window, cx), return_offset: self.scroll.offset(),
                label, temporary: response["name_state"] == "temporary", name, feedback, return_focus,
                apply_focus: cx.focus_handle().tab_index(51).tab_stop(true), applied: false })
        })();
        match result
        {
            Ok(editor) =>
            {
                editor.name.read(cx).focus.clone().focus(window, cx);
                self.object_name = Some(editor);
                self.compact_design.edit_properties();
                self.error = None;
                self.scroll.set_offset(Default::default());
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 이름만 새 개정에 적용하고 주 창의 저장 흐름으로 돌아간다.
    pub(super) fn apply_object_name(&mut self, command: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(mut editor) = self.object_name.take_if(|editor| editor.command == command) else
        {
            return;
        };
        if editor.focus_invalid_name(window, cx)
        {
            self.object_name = Some(editor);
            self.error = None;
            cx.notify();
            return;
        }
        let result = (|| -> Result<()> {
            if !editor.applied
            {
                let name = editor.name.read(cx).committed_value()
                    .ok_or(Error::Conflict("이름의 한글 입력 조합을 먼저 마치십시오."))?;
                let receipt = self.project.apply_desktop_object_name(
                    editor.revision, editor.command, editor.kind, editor.id, name,
                )?;
                self.pending_name = Some(PendingName::new(
                    editor.revision, receipt.new_revision, editor.id, editor.comparison(name),
                ));
                if editor.navigation.is_some()
                {
                    self.board_edit.clear_checked_location();
                }
                editor.applied = true;
            }
            self.sync_design(false)
        })();
        match result
        {
            Ok(()) =>
            {
                self.error = None;
                if let Some(focus) = &self.board_save_focus
                {
                    focus.focus(window, cx);
                }
            }
            Err(error) =>
            {
                if editor.applied
                {
                    editor.apply_focus.focus(window, cx);
                }
                else
                {
                    editor.name.read(cx).focus.clone().focus(window, cx);
                }
                self.object_name = Some(editor);
                self.error = Some(crate::core_display::error(&error));
            }
        }
        cx.notify();
    }

    /// @brief 명시적 취소 또는 검토한 초안 버리기에서만 진입 당시의 선택과 초점을 복원한다.
    pub(super) fn cancel_object_name(&mut self, command: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.object_name.as_ref().is_some_and(|editor| editor.command == command && !editor.applied)
        {
            if let Some(editor) = self.object_name.take()
            {
                if let Some(navigation) = editor.navigation
                {
                    self.selected = navigation.selection;
                    self.compact_design.restore_navigation();
                }
                self.scroll.set_offset(editor.return_offset);
                editor.return_focus.focus(window, cx);
            }
            self.error = None;
            cx.notify();
        }
    }
}
