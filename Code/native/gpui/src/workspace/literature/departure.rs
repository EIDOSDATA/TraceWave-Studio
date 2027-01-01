//! @brief 후보 창을 닫거나 도체를 적용할 때 카드별로 미적용 입력을 보호한다.

use super::{Draft, LiteratureView, Workspace, control, label, rows, section_title};
use gpui::{App, Context, Div, KeyDownEvent, Window, div, prelude::*, rgb};

impl Draft
{
    /// @brief 숨긴 직접 입력과 조합 중인 값도 보존할 편집으로 본다.
    pub(super) fn changed(&self, cx: &App) -> bool
    {
        self.binding.is_some() || self.target.is_some() || self.recipe.is_some() || self.target_size ||
            self.fields.iter().any(|field|
            {
                field.from_card != field.initial_source ||
                    field.note.read(cx).committed_value() != Some(field.initial.as_str())
            })
    }
}

impl LiteratureView
{
    /// @brief 이번 요청에 포함되지 않은 직접 치수와 초기식 입력은 같은 카드의 다음 편집까지 유지한다.
    pub(super) fn reset_applied_fields(&mut self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let card = self.card();
        let draft = &self.drafts[self.selected];
        let next = Draft::new(card, &self.scroll, window, cx);
        let pending = draft.fields.iter().enumerate().filter_map(|(index, field)|
        {
            if draft.editable(card, index).is_some() ||
                field.note.read(cx).committed_value() == Some(field.initial.as_str())
            {
                return None;
            }
            Some(index)
        }).collect::<Vec<_>>();
        let mut previous = std::mem::replace(&mut self.drafts[self.selected], next);
        for index in pending
        {
            std::mem::swap(&mut self.drafts[self.selected].fields[index], &mut previous.fields[index]);
        }
    }

    /// @brief 도체 적용 후 같은 카드나 다른 카드에서 별도 편집이 남았는지 확인한다.
    pub(super) fn has_edits(&self, cx: &App) -> bool
    {
        self.drafts.iter().any(|draft| draft.changed(cx))
    }

    /// @brief 모든 초안을 버리는 명령은 사용자가 확인한 뒤에만 실행한다.
    pub(super) fn confirm_departure(&self, cx: &mut Context<Workspace>) -> Div
    {
        let action = if self.closing == Some(true)
        {
            "초안 버리고 창 닫기"
        }
        else
        {
            "초안 버리고 설계로"
        };
        let names = rows(&self.context["cards"]).iter().zip(&self.drafts)
            .filter(|(_, draft)| draft.changed(cx)).map(|(card, _)| super::captions::title(card)).collect::<Vec<_>>();
        div().flex().flex_col().p_4().gap_3().bg(rgb(0xf8fafc))
            .child(section_title("적용하지 않은 문헌 입력이 있습니다"))
            .child(label("literature-edited-cards", names.join(" · ")))
            .child(label("literature-discard-description", "초안을 버리면 위 카드에서 편집한 값이 사라집니다.".into()))
            .child(div().flex().gap_2()
                .child(control("literature-stay", "계속 편집", 70).track_focus(&self.stay_focus)
                    .on_click(cx.listener(|workspace, _, window, cx| workspace.keep_literature(window, cx))))
                .child(control("literature-discard", action, 71)
                    .on_click(cx.listener(|workspace, _, window, cx|
                    {
                        let closing = workspace.literature.as_ref().and_then(|view| view.closing);
                        if let Some(close_window) = closing
                        {
                            workspace.finish_literature(window, cx);
                            if close_window && workspace.prepare_window_close(window, cx)
                            {
                                window.remove_window();
                            }
                        }
                    }))))
    }

    /// @brief 편집기, 검토와 확인 창에서 Esc 입력을 개별 단계로 처리한다.
    pub(in crate::workspace) fn surface(&self, compact: bool, cx: &mut Context<Workspace>) -> Div
    {
        div().flex().flex_col().flex_1().min_h_0()
            .on_key_down(cx.listener(|workspace, event: &KeyDownEvent, window, cx|
            {
                if event.keystroke.key == "escape"
                {
                    cx.stop_propagation();
                    if workspace.literature.as_ref().is_some_and(|view| view.closing.is_some())
                    {
                        workspace.keep_literature(window, cx);
                    }
                    else
                    {
                        workspace.close_literature(window, cx);
                    }
                }
            }))
            .child(self.render(compact, cx))
    }
}

impl Workspace
{
    /// @brief 닫기 단추와 창 닫기 요청은 같은 보호 절차를 거친다.
    pub(in crate::workspace) fn block_literature_close(&mut self, closing: bool, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        let Some(view) = &mut self.literature else
        {
            return false;
        };
        if !view.has_edits(cx)
        {
            return false;
        }
        if view.closing.is_none() && view.preview.is_some()
        {
            view.review_controls.remember(window);
        }
        view.closing = Some(closing);
        view.pdf.reset();
        view.review_frame.expire();
        view.stay_focus.focus(window, cx);
        cx.notify();
        true
    }

    /// @brief 닫기 취소 시 기존 검토와 입력을 그대로 다시 표시한다.
    fn keep_literature(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.literature
        {
            view.closing = None;
            if view.preview.is_some()
            {
                let focus = view.review_controls.restore().unwrap_or_else(|| view.review_focus.clone());
                focus.focus(window, cx);
            }
            else if view.editing
            {
                view.review_focus.focus(window, cx);
            }
            else
            {
                view.search.read(cx).focus.clone().focus(window, cx);
            }
            cx.notify();
        }
    }

    /// @brief 편집 중이거나 적용 후 남아 있는 다른 카드의 입력을 확인한다.
    pub(super) fn close_literature(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.block_literature_close(false, window, cx)
        {
            self.finish_literature(window, cx);
        }
    }
}
