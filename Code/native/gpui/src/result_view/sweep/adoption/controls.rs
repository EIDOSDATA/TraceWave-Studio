//! @brief 채택 대화상자의 키보드와 Windows 접근성 실행을 같은 검토 동작에 연결한다.

use super::{Draft, Page, Workspace, alert, close, delivery, focus, request_close, review};
use crate::result_view::workbench::command;
use crate::workspace::{FocusTarget, control};
use gpui::{AccessibleAction, App, Context, Div, FocusHandle, Role, Stateful, Window, div, prelude::*, rgb};
use serde_json::Value;
use std::rc::Rc;

pub(super) struct Controls
{
    pub(super) tabs: [FocusTarget; 3],
    check: FocusTarget,
    pub(super) publish: FocusTarget,
    pub(super) close: FocusTarget,
    pub(super) keep: FocusTarget,
    discard: FocusTarget,
    drawings: [FocusTarget; 2],
    source: FocusTarget,
}

impl Controls
{
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            tabs: [51, 52, 53].map(|index| FocusTarget::new(index, window, cx)),
            check: FocusTarget::new(57, window, cx),
            publish: FocusTarget::new(58, window, cx),
            close: FocusTarget::new(59, window, cx),
            keep: FocusTarget::new(59, window, cx),
            discard: FocusTarget::new(60, window, cx),
            drawings: [61, 62].map(|index| FocusTarget::new(index, window, cx)),
            source: FocusTarget::new(61, window, cx),
        }
    }
}

/// @brief 가려진 버튼의 접근성 실행에도 포인터와 같은 입력·초점 검사를 적용한다.
pub(super) fn trigger(
    button: Stateful<Div>, cx: &mut Context<Workspace>,
    invoke: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> Stateful<Div>
{
    let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx| invoke(workspace, window, cx)));
    let click = activate.clone();
    button.on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
}

fn choice(id: &'static str, title: &'static str, order: isize, selected: bool) -> Stateful<Div>
{
    control(id, title, order).when(selected, |button|
    {
        button.aria_label(format!("{title} · 선택됨")).bg(rgb(0xe5eefc)).border_color(rgb(0x1464ce))
    })
}

impl Draft
{
    /// @brief 조합을 완료하지 않은 입력이 화면에서 사라지지 않도록 초점을 돌려준다.
    pub(super) fn composing(&self, cx: &App) -> Option<FocusHandle>
    {
        [&self.name, &self.path, &self.reason].into_iter()
            .find(|field| field.value(cx).is_err()).map(|field| field.handle(cx))
    }

    pub(super) fn tabs(&self, cx: &mut Context<Workspace>) -> Div
    {
        let pages = [("sweep-adoption-tab-copy", "새 작업 사본", Page::Copy),
            ("sweep-adoption-tab-candidate", "후보 검토", Page::Candidate),
            ("sweep-adoption-tab-source", "출처와 조건", Page::Source)];
        let mut row = div().flex().flex_wrap().gap_2();
        for (index, (id, title, page)) in pages.into_iter().enumerate()
        {
            let button = choice(id, title, 51 + index as isize, page == self.page);
            row = row.child(self.controls.tabs[index].track(trigger(button, cx, move |workspace, window, cx|
            {
                let target = workspace.update_results(|view, _|
                {
                    let draft = view.sweep.adoption.as_mut()?;
                    if let Some(handle) = draft.composing(cx)
                    {
                        return Some(handle);
                    }
                    draft.page = page;
                    Some(draft.controls.tabs[index].handle())
                }).flatten();
                focus(target, window, cx);
            })));
        }
        row
    }

    /// @brief 확인한 입력과 현재 입력이 동일하고 등록한 사본 경로가 있는 경우에만 게시를 표시한다.
    pub(super) fn actions(&self, current: Option<&Value>, cx: &mut Context<Workspace>) -> Div
    {
        let mut row = div().id("sweep-adoption-actions").flex().flex_wrap().gap_2();
        if self.can_review(cx)
        {
            let button = control("sweep-adoption-review", "후보 / 저장 위치 검토", 57);
            row = row.child(self.controls.check.track(trigger(button, cx, review)));
        }
        if self.workspace_available && current.is_some_and(|review| review["can_apply"] == true)
        {
            let button = control("sweep-adoption-publish", "검토한 새 사본 생성", 58);
            row = row.child(self.controls.publish.track(trigger(button, cx, delivery::publish)));
        }
        let button = control("sweep-adoption-close", "채택 검토 닫기", 59);
        div().child(row.child(self.controls.close.track(trigger(button, cx, request_close))))
    }

    /// @brief 확인하는 동안에는 검토 입력과 게시 명령을 숨겨 사본을 실수로 만들지 않도록 한다.
    pub(super) fn confirmation(&self, cx: &mut Context<Workspace>) -> Div
    {
        let keep = command(control("sweep-adoption-keep", "계속 검토", 59), cx, |view, _|
        {
            let draft = view.sweep.adoption.as_mut()?;
            draft.confirm_discard = false;
            Some(draft.controls.close.handle())
        });
        let discard = trigger(control("sweep-adoption-discard", "입력 버리고 닫기", 60), cx, close);
        div().child(div().id("sweep-adoption-dialog").accessibility_id("sweep-adoption-dialog").role(Role::Dialog)
            .aria_label("채택 검토 닫기").p_3().flex().flex_col().gap_2()
            .child(alert("sweep-adoption-discard-question", "입력한 사본 이름, 경로와 사유를 버리시겠습니까?".to_owned()))
            .child(div().flex().flex_wrap().gap_2().child(self.controls.keep.track(keep))
                .child(self.controls.discard.track(discard))))
    }

    pub(super) fn drawings(&self, cx: &mut Context<Workspace>) -> Div
    {
        let buttons = [("sweep-adoption-before", "기준 도형"), ("sweep-adoption-after", "후보 도형")];
        let mut row = div().flex().flex_wrap().gap_2();
        for (index, (id, title)) in buttons.into_iter().enumerate()
        {
            let button = choice(id, title, 61 + index as isize, self.show_before == (index == 0));
            row = row.child(self.controls.drawings[index].track(command(button, cx, move |view, _|
            {
                let draft = view.sweep.adoption.as_mut()?;
                draft.show_before = index == 0;
                Some(draft.controls.drawings[index].handle())
            })));
        }
        row
    }

    pub(super) fn evidence(&self, cx: &mut Context<Workspace>) -> Div
    {
        let button = control("sweep-adoption-show-source", "고정 출처 식별자", 61).aria_expanded(self.show_evidence);
        self.controls.source.track(command(button, cx, |view, _|
        {
            let draft = view.sweep.adoption.as_mut()?;
            draft.show_evidence = !draft.show_evidence;
            Some(draft.controls.source.handle())
        }))
    }
}
