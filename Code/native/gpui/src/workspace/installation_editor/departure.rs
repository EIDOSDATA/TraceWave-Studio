//! @brief 설치 시나리오를 바꾸거나 설계와 본창으로 복귀할 때 미검토 입력을 보호한다.

use super::{InstallationEditor, Workspace, control, label, section_title};
use gpui::{Context, Div, KeyDownEvent, Window, div, prelude::*};
use uuid::Uuid;

/// @brief 미적용 초안을 버리기로 한 경우에만 계속할 동작이다.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Departure
{
    Select(Uuid),
    Design,
    Window,
}

impl InstallationEditor
{
    /// @brief 미저장 개정을 보존하며 적용 전의 입력은 확인을 거쳐 버린다.
    fn block(&mut self, action: Departure, window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        if self.applied.is_some()
        {
            if action == Departure::Window
            {
                self.error = Some("적용한 설치 조건을 저장한 뒤 창을 닫으십시오.".to_owned());
                self.action_focus.focus(window, cx);
                cx.notify();
            }
            return action != Departure::Design;
        }
        if self.draft.current(cx).as_ref().ok() == Some(&self.source.fields)
        {
            return false;
        }
        self.departure = Some(action);
        self.stay_focus.focus(window, cx);
        cx.notify();
        true
    }

    /// @brief 현재 선택한 시나리오와 입력을 버린 뒤 이동할 곳을 명시한다.
    pub(super) fn confirmation(&self, action: Departure, cx: &mut Context<Workspace>) -> Div
    {
        let title = match action
        {
            Departure::Select(_) => "입력 버리고 시나리오 전환",
            Departure::Design => "입력 버리고 설계로",
            Departure::Window => "입력 버리고 창 닫기",
        };
        div().w_full().flex().flex_col().gap_3().p_3()
            .child(section_title("적용하지 않은 설치 조건이 있습니다"))
            .child(label("installation-leave-name", format!("{} · {}",
                self.source.fields.values["name"], self.source.scenario)))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("installation-stay", "계속 편집", 1).track_focus(&self.stay_focus)
                    .on_click(cx.listener(|workspace, _, window, cx| workspace.keep_installation(window, cx))))
                .child(control("installation-discard", title, 2)
                    .on_click(cx.listener(|workspace, _, window, cx|
                    {
                        if let Some(action) = workspace.installation_editor.as_mut().and_then(|editor| editor.departure.take())
                        {
                            workspace.resume_installation(action, window, cx);
                        }
                    }))))
    }
}

impl Workspace
{
    /// @brief 운영체제의 닫기 요청에서도 현재 입력과 개정을 확인한다.
    pub(in crate::workspace) fn block_installation_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        self.installation_editor.as_mut().is_some_and(|editor| editor.block(Departure::Window, window, cx))
    }

    /// @brief 현재 입력이 바뀌지 않았을 때만 바로 이동한다.
    pub(super) fn leave_installation(&mut self, action: Departure, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.installation_editor.as_mut().is_some_and(|editor| !editor.block(action, window, cx))
        {
            self.resume_installation(action, window, cx);
        }
    }

    /// @brief 이탈을 취소하면 확인 전에 작성한 값과 검토 결과를 유지한다.
    fn keep_installation(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(editor) = &mut self.installation_editor
        {
            editor.departure = None;
            if editor.review.is_some()
            {
                editor.action_focus.focus(window, cx);
            }
            else
            {
                editor.draft.focus(window, cx);
            }
            cx.notify();
        }
    }

    /// @brief 본창을 닫을 때 다른 편집과 실행 중인 작업자의 보호 절차도 유지한다.
    fn resume_installation(&mut self, action: Departure, window: &mut Window, cx: &mut Context<Self>)
    {
        match action
        {
            Departure::Select(id) => self.load_installation(Some(id), window, cx),
            Departure::Design => self.finish_installation(window, cx),
            Departure::Window =>
            {
                self.finish_installation(window, cx);
                if self.prepare_window_close(window, cx)
                {
                    window.remove_window();
                }
            }
        }
    }

    /// @brief 설계 선택을 유지하고 편집기를 열기 전 초점을 복원한다.
    pub(super) fn finish_installation(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(focus) = self.installation_editor.take().and_then(|editor| editor.return_focus)
        {
            focus.focus(window, cx);
        }
        else
        {
            self.focus_saved_design(window, cx);
        }
        cx.notify();
    }

    /// @brief 입력기 조합 중에는 Esc와 저장 키를 설치 조건 명령으로 가로채지 않는다.
    pub(super) fn installation_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &self.installation_editor else
        {
            return;
        };
        let key = &event.keystroke;
        if key.key == "escape" && editor.departure.is_some()
        {
            self.keep_installation(window, cx);
        }
        else if editor.draft.current(cx).is_err()
        {
            return;
        }
        else if key.key == "escape"
        {
            self.leave_installation(Departure::Design, window, cx);
        }
        else if key.key == "s" && key.modifiers.control && !key.modifiers.alt
        {
            self.save_installation(window, cx);
        }
        else
        {
            return;
        }
        cx.stop_propagation();
    }
}
