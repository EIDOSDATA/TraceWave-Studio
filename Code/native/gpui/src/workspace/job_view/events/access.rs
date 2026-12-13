//! @brief 현재 검색 결과나 열려 있는 원문에만 키보드·포인터·접근성 명령을 전달한다.

use super::*;
use gpui::{AccessibleAction, Stateful};
use std::rc::Rc;

/// @brief 이전 페이지의 같은 순번이나 닫힌 진단으로 전달된 명령은 실행하지 않는다.
pub(in crate::workspace::job_view) fn action(
    button: Stateful<Div>, owner: Uuid, cx: &mut Context<Workspace>,
    run: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> Stateful<Div>
{
    let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
    {
        if workspace.pane != super::super::Pane::Jobs
        {
            return;
        }
        let current = workspace.jobs.as_ref().and_then(|jobs|
        {
            if let Some(log) = &jobs.log
            {
                return Some(log.owner);
            }
            let events = jobs.events.as_ref()?;
            Some(events.diagnostic.as_ref().map_or(events.owner, |review| review.owner))
        });
        if current == Some(owner)
        {
            run(workspace, window, cx);
        }
    }));
    let click = activate.clone();
    button.on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
}
