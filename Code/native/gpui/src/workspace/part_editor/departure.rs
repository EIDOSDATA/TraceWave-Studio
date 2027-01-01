//! @brief 물체 선택, 설계 복귀와 본창 종료 전 미검토 변경을 보호한다.

use super::{Import, PartEditor, Workspace, control, label, section_title};
use gpui::{Context, Div, KeyDownEvent, Role, Window, div, prelude::*};
use uuid::Uuid;

/// @brief 입력을 버린 뒤 재개할 사용자 동작이다.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Departure
{
    Select(Uuid),
    Reset,
    CancelImport,
    Design,
    Window,
}

/// @brief 같은 물체로 다시 이동하는 경우에도 이번에 확인한 입력에만 폐기 요청을 허용한다.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Confirmation
{
    action: Departure,
    token: Uuid,
}

impl Confirmation
{
    pub(super) fn new(action: Departure) -> Self
    {
        Self { action, token: Uuid::new_v4() }
    }

    /// @brief 지난 명령이 도착하면 현재 결정은 그대로 두고, 일치한 결정만 한 번 꺼낸다.
    pub(super) fn consume(self, pending: &mut Option<Self>) -> Option<Departure>
    {
        pending.take_if(|current| *current == self).map(|decision| decision.action)
    }
}

impl PartEditor
{
    /// @brief 입력 폐기 여부를 정하기 전에는 다른 설정으로 초점을 넘기지 않는다.
    pub(in crate::workspace) fn confirmation_focus(&self) -> Option<&gpui::FocusHandle>
    {
        self.departure.map(|_| &self.stay_focus)
    }

    /// @brief 적용한 개정은 본창에서 저장하기 전까지 종료하지 않는다.
    fn block(&mut self, action: Departure, window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        if self.departure.is_some()
        {
            self.stay_focus.focus(window, cx);
            return true;
        }
        if action != Departure::CancelImport && self.block_import_departure(cx)
        {
            return true;
        }
        if self.applied.is_some()
        {
            if action == Departure::Window
            {
                self.error = Some("적용한 외부 물체 개정을 저장한 뒤 창을 닫으십시오.".to_owned());
                self.action_focus.focus(window, cx);
                cx.notify();
            }
            return action != Departure::Design;
        }
        if let Departure::Select(id) = action && self.source.id == Some(id)
        {
            self.focus_current(window, cx);
            return true;
        }
        let changed = if action == Departure::CancelImport
        {
            self.import_changed(cx)
        }
        else
        {
            self.draft.current(cx).map(|draft| draft != self.source.fields)
        };
        match changed
        {
            Ok(false) => return false,
            Err(error) =>
            {
                self.error = Some(error.to_string());
                cx.notify();
                return true;
            }
            Ok(true) => {}
        }
        self.departure = Some(Confirmation::new(action));
        self.leave_scroll.set_offset(Default::default());
        self.stay_focus.focus(window, cx);
        cx.notify();
        true
    }

    /// @brief 확인 화면에서는 계속 편집에 먼저 초점을 둔다.
    pub(super) fn confirmation(&self, decision: Confirmation, cx: &mut Context<Workspace>) -> Div
    {
        let action = decision.action;
        let current = move |workspace: &Workspace| workspace.part_editor.as_ref()
            .is_some_and(|editor| editor.departure == Some(decision));
        let discard = match action
        {
            Departure::Select(_) => "입력 버리고 다른 물체 열기",
            Departure::Reset => "입력 버리고 저장값 복원",
            Departure::CancelImport => "입력 버리고 가져오기 취소",
            Departure::Design => "입력 버리고 설계로",
            Departure::Window => "입력 버리고 창 닫기",
        };
        let details = if let Some(Import::Ready(draft)) = &self.import
        {
            draft.cancel_summary(cx)
        }
        else
        {
            self.pending_placement(action, cx)
        };
        div().w_full().min_h_0().flex().flex_col().gap_3().p_3()
            .child(section_title("적용하지 않은 외부 물체 입력이 있습니다"))
            .child(label("part-leave-warning", "버린 입력은 되살릴 수 없습니다. STEP 원본과 저장된 배치는 유지됩니다.".to_owned()))
            .child(div().id("part-leave-details").accessibility_id("part-leave-details").role(Role::Group)
                .aria_label("버리기 전 외부 물체 입력 비교").w_full().min_h_0().overflow_y_scroll()
                .track_scroll(&self.leave_scroll)
                .child(label("part-leave-project", self.title.to_string())).child(details))
            .child(div().id(format!("part-decision-{}", decision.token)).flex_none().flex().flex_wrap().gap_2()
                .child(control("part-stay", "계속 편집", 1).track_focus(&self.stay_focus)
                    .on_click(cx.listener(move |workspace, _, window, cx|
                    {
                        if current(workspace)
                        {
                            workspace.keep_part(window, cx);
                        }
                    })))
                .child(control("part-discard", discard, 2)
                    .on_click(cx.listener(move |workspace, _, window, cx|
                    {
                        if let Some(action) = workspace.part_editor.as_mut().and_then(|editor| decision.consume(&mut editor.departure))
                        {
                            workspace.resume_part(action, window, cx);
                        }
                    }))))
    }
}

impl Workspace
{
    /// @brief 본창 닫기 요청에도 동일하게 변경 여부를 검사한다.
    pub(in crate::workspace) fn block_part_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        self.part_editor.as_mut().is_some_and(|editor| editor.block(Departure::Window, window, cx))
    }

    /// @brief 보존하거나 버릴 초안이 없는 경우만 즉시 이동한다.
    pub(super) fn leave_part(&mut self, action: Departure, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.part_editor.as_mut().is_some_and(|editor| !editor.block(action, window, cx))
        {
            self.resume_part(action, window, cx);
        }
    }

    /// @brief 이탈을 취소한 뒤 기존 입력 또는 검토 상태로 복귀한다.
    fn keep_part(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(editor) = &mut self.part_editor
        {
            editor.departure = None;
            if let Some(Import::Ready(draft)) = &editor.import
            {
                draft.focus_name(window, cx);
            }
            else
            {
                editor.focus_current(window, cx);
            }
            cx.notify();
        }
    }

    /// @brief 본창 종료는 기존 작업자 회수 절차를 통과한 뒤 진행한다.
    fn resume_part(&mut self, action: Departure, window: &mut Window, cx: &mut Context<Self>)
    {
        match action
        {
            Departure::Select(id) => self.select_part(id, window, cx),
            Departure::CancelImport => self.discard_step_import(window, cx),
            Departure::Reset =>
            {
                if let Some(editor) = &mut self.part_editor && editor.applied.is_none()
                {
                    editor.draft = super::Draft::new(&editor.source.fields, &editor.scroll, window, cx);
                    editor.review = None;
                    editor.error = None;
                    editor.focus_current(window, cx);
                    cx.notify();
                }
            }
            Departure::Design => self.finish_part(window, cx),
            Departure::Window =>
            {
                self.finish_part(window, cx);
                if self.prepare_window_close(window, cx)
                {
                    window.remove_window();
                }
            }
        }
    }

    /// @brief 설계로 복귀할 때 호출 위치에 초점을 돌려준다.
    pub(super) fn finish_part(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(focus) = self.part_editor.take().and_then(|editor| editor.return_focus)
        {
            focus.focus(window, cx);
        }
        else
        {
            self.focus_saved_design(window, cx);
        }
        cx.notify();
    }

    /// @brief 조합 중인 키를 가로채지 않고 검토되지 않은 저장도 차단한다.
    pub(super) fn part_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &self.part_editor else
        {
            return;
        };
        let key = &event.keystroke;
        let scroll = if editor.departure.is_some()
        {
            Some(&editor.leave_scroll)
        }
        else if editor.review.is_some() && editor.import.is_none()
        {
            Some(&editor.scroll)
        }
        else
        {
            None
        };
        if !key.modifiers.modified() && let Some(scroll) = scroll
            && crate::list_navigation::scroll_detail(scroll, &key.key)
        {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let save = key.key == "s" && key.modifiers.control && !key.modifiers.alt;
        if key.key != "escape" && !save
        {
            return;
        }
        if key.key == "escape" && editor.departure.is_some()
        {
            self.keep_part(window, cx);
        }
        else if editor.departure.is_some() || editor.draft.current(cx).is_err() || editor.import_changed(cx).is_err()
        {
            return;
        }
        else if editor.import.is_some() && editor.applied.is_none() && key.key == "escape"
        {
            self.leave_part(Departure::CancelImport, window, cx);
        }
        else if key.key == "escape"
        {
            self.leave_part(Departure::Design, window, cx);
        }
        else
        {
            self.save_part(window, cx);
        }
        cx.stop_propagation();
    }
}
