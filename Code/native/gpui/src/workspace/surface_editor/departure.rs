//! @brief 레코드 전환, 새 표면층, 설계 복귀와 창 종료 전에 입력을 보호한다.

use super::{SurfaceEditor, Workspace, control, label, section_title, text};
use gpui::{Context, Div, KeyDownEvent, Window, div, prelude::*};
use uuid::Uuid;

/// @brief 사용자가 입력을 버리기로 결정한 뒤 다시 실행할 동작이다.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Departure
{
    Select(Option<Uuid>),
    Reset(Option<Uuid>),
    Design,
    Window,
}

impl SurfaceEditor
{
    /// @brief 미적용 입력과 적용 후 미저장 개정을 구분한다.
    fn block(&mut self, action: Departure, window: &mut Window, cx: &mut Context<Workspace>) -> bool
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
                self.error = Some("표면층 개정을 저장한 뒤 창을 닫으십시오.".to_owned());
                self.action_focus.focus(window, cx);
                cx.notify();
            }
            return action != Departure::Design;
        }
        if let Departure::Select(Some(id)) = action
            && self.source.id == Some(id)
        {
            self.focus_input(window, cx);
            return true;
        }
        let Ok(fields) = self.draft.current(cx) else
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
            self.draft.openings.iter().chain(self.draft.notes.values()).chain([&self.draft.reason])
                .any(|input| &input.handle() == focus)
        });
        self.departure = Some(action);
        self.stay_focus.focus(window, cx);
        cx.notify();
        true
    }

    /// @brief 사용자가 초안을 버린 뒤 진행할 동작을 명시한다.
    pub(super) fn confirmation(&self, action: Departure, cx: &mut Context<Workspace>) -> Div
    {
        let discard = match action
        {
            Departure::Reset(Some(_)) => "입력 버리고 저장값 복원",
            Departure::Reset(None) => "입력 버리고 새 표면층 초기화",
            Departure::Window => "입력 버리고 창 닫기",
            Departure::Design => "입력 버리고 설계로",
            Departure::Select(None) => "입력 버리고 새 표면층 열기",
            Departure::Select(Some(_)) => "입력 버리고 다른 층 열기",
        };
        let name = text(&self.source.fields.values["name"]);
        div().w_full().flex().flex_col().gap_3().p_3()
            .child(section_title("적용하지 않은 표면층 입력이 있습니다"))
            .child(div().id("surface-leave-details").min_h_0().overflow_y_scroll().flex().flex_col().gap_2()
                .child(label("surface-leave-project", self.title.to_string()))
                .child(label("surface-leave-original", format!("저장한 이름 {name} · 개구 {}개", self.source.fields.openings.len())))
                .when_some(self.draft.current(cx).ok(), |panel, draft| panel
                    .child(label("surface-leave-draft", format!("입력한 이름 {} · 개구 {}개",
                        text(&draft.values["name"]), draft.openings.len())))
                    .child(label("surface-leave-reason", format!("변경 사유  {}", draft.reason)))))
            .child(div().flex().flex_none().flex_wrap().gap_2()
                .child(control("surface-stay", "계속 편집", 1).track_focus(&self.stay_focus)
                    .on_click(cx.listener(|workspace, _, window, cx| workspace.keep_surface(window, cx))))
                .child(control("surface-discard", discard, 2)
                    .on_click(cx.listener(|workspace, _, window, cx| workspace.discard_surface(window, cx)))))
    }
}

impl Workspace
{
    /// @brief 본창 종료 시에도 같은 확인 절차를 사용한다.
    pub(in crate::workspace) fn block_surface_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        self.surface_editor.as_mut().is_some_and(|editor| editor.block(Departure::Window, window, cx))
    }

    /// @brief 레코드 선택과 설계 복귀의 진입점이다.
    pub(super) fn leave_surface(&mut self, action: Departure, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.surface_editor.as_mut().is_some_and(|editor| !editor.block(action, window, cx))
        {
            self.resume_surface_action(action, window, cx);
        }
    }

    /// @brief 검토 결과와 편집값을 유지한다.
    fn keep_surface(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(editor) = &mut self.surface_editor
        {
            editor.departure = None;
            if editor.review.is_some()
            {
                editor.action_focus.focus(window, cx);
            }
            else if let Some(focus) = editor.resume_focus.take()
            {
                focus.focus(window, cx);
            }
            else
            {
                editor.focus_input(window, cx);
            }
            cx.notify();
        }
    }

    /// @brief 확인한 동작은 한 번만 재개한다.
    fn discard_surface(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(action) = self.surface_editor.as_mut().and_then(|editor| editor.departure.take())
        {
            self.resume_surface_action(action, window, cx);
        }
    }

    /// @brief 창 종료 전 기존 작업자 회수와 다른 편집 보호를 유지한다.
    fn resume_surface_action(&mut self, action: Departure, window: &mut Window, cx: &mut Context<Self>)
    {
        match action
        {
            Departure::Select(id) | Departure::Reset(id) => self.load_surface(id, window, cx),
            Departure::Design => self.finish_surface(window, cx),
            Departure::Window =>
            {
                self.finish_surface(window, cx);
                if self.prepare_window_close(window, cx)
                {
                    window.remove_window();
                }
            }
        }
    }

    /// @brief 호출한 작업 영역으로 초점을 돌린다.
    pub(super) fn finish_surface(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(focus) = self.surface_editor.take().and_then(|editor| editor.return_focus)
        {
            focus.focus(window, cx);
        }
        else
        {
            self.focus_saved_design(window, cx);
        }
        cx.notify();
    }

    /// @brief 조합 중의 Esc를 IME에 맡기고 Ctrl+S로 검토 단계를 건너뛰지 않는다.
    pub(super) fn surface_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &self.surface_editor else
        {
            return;
        };
        let key = &event.keystroke;
        if key.key == "escape" && editor.departure.is_some()
        {
            self.keep_surface(window, cx);
        }
        else if editor.draft.current(cx).is_err()
        {
            return;
        }
        else if key.key == "escape"
        {
            self.leave_surface(Departure::Design, window, cx);
        }
        else if key.key == "s" && key.modifiers.control && !key.modifiers.alt
        {
            self.save_surface(window, cx);
        }
        else if editor.departure.is_none() && editor.review.is_some() && !key.modifiers.modified()
            && crate::list_navigation::scroll_detail(&editor.scroll, &key.key)
        {
            // @brief 검토·적용 화면에서만 개구 배치와 원본 사이를 키보드로 이동한다.
            cx.notify();
        }
        else
        {
            return;
        }
        cx.stop_propagation();
    }
}
