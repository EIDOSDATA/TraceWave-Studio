//! @brief 선택한 ZIP의 내부 대조는 백그라운드에서 수행하고 바뀐 화면의 초점을 가져오지 않는다.

use super::*;
use scope::Verified;

/// @brief 키보드, 마우스와 접근성 호출은 같은 보존 사본 대조를 시작한다.
pub(super) fn button(package: Value, cx: &mut Context<Workspace>) -> Stateful<Div>
{
    let start = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
    {
        begin(workspace, &package, window, cx);
    }));
    let click = start.clone();
    control("handoff-verify", "보존 ZIP 대조", 115)
        .on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| start(&(), window, cx))
}

/// @brief 등록 정보와 원문을 한 번 확인한 뒤 같은 바이트에서 보고서 또는 복원 색인을 검증한다.
fn begin(workspace: &mut Workspace, package: &Value, window: &mut Window, cx: &mut Context<Workspace>)
{
    let request = Uuid::new_v4();
    let pending = workspace.edit_output(|view, project|
    {
        let form = &mut view.handoff;
        if view.mode != Mode::Handoff || form.checking.is_some() || form.ready().is_err() || &form.published != package
        {
            return None;
        }
        match form.verify_copy(project, package)
        {
            Ok(copy) =>
            {
                form.verified = None;
                form.checking = Some(request);
                form.check_failed = false;
                view.error = None;
                Some((form.kind, copy, form.focus.publication.handle()))
            }
            Err(error) =>
            {
                form.check_failed = true;
                form.buttons.verify.reveal_after_layout(&form.buttons.page);
                view.error = Some(error.to_string());
                None
            }
        }
    }).flatten();
    cx.notify();
    let Some((kind, copy, focus)) = pending else
    {
        return;
    };
    focus.focus(window, cx);
    let package = package.clone();
    cx.spawn_in(window, async move |entity, cx|
    {
        let result = cx.background_executor().spawn(async move
        {
            copy.into_verified_scope(kind).and_then(|scope| Verified::new(package, scope))
                .map_err(|error| error.to_string())
        }).await;
        let _ = cx.update(|window, cx|
        {
            let _ = entity.update(cx, |workspace, cx|
            {
                let target = workspace.edit_output(|view, _|
                {
                    let form = &mut view.handoff;
                    if form.checking != Some(request)
                    {
                        return None;
                    }
                    form.checking = None;
                    match result
                    {
                        Ok(checked) if checked.matches(&form.published) =>
                        {
                            form.verified = Some(checked);
                            (view.mode == Mode::Handoff && focus.is_focused(window))
                                .then(|| form.focus.verified.handle())
                        }
                        Ok(_) => None,
                        Err(message) =>
                        {
                            form.check_failed = true;
                            form.notice = Some((message, true));
                            None
                        }
                    }
                }).flatten();
                if let Some(target) = target
                {
                    target.focus(window, cx);
                }
                cx.notify();
            });
        });
    }).detach();
}
