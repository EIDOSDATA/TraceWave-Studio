//! @brief 전계 단면을 고정한 편집기의 이동과 등록 명령을 한 곳에서 검증한다.

use super::{Draft, ResultView, Review, Selection, Tab, Values, Workspace, control, identity};
use gpui::{AccessibleAction, Context, Div, Stateful, Window, prelude::*};
use std::rc::Rc;
use tracewave_core::Project;
use uuid::Uuid;

/// @brief 마우스, 키보드와 접근성 실행 요청을 같은 검증 절차로 전달한다.
pub(super) fn bind(
    button: Stateful<Div>, cx: &mut Context<Workspace>,
    callback: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> Stateful<Div>
{
    let action = Rc::new(cx.listener(move |workspace, _: &(), window, cx| callback(workspace, window, cx)));
    let click = action.clone();
    button.on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| action(&(), window, cx))
}

/// @brief 사용자가 읽은 판정과 같은 단면에서만 새 연구를 시작한다.
pub(in crate::result_view::study::adaptive) fn open_button(
    id: Uuid, generation: Uuid, cx: &mut Context<Workspace>,
) -> Stateful<Div>
{
    let button = control("study-adaptive-new", "같은 영역으로 새 연구", 50);
    bind(button, cx, move |workspace, window, cx|
    {
        if workspace.has_input_review()
        {
            return;
        }
        workspace.update_results(|view, project|
        {
            if view.tab != Tab::Studies || view.study.selected != Some(Selection::Native(id))
                || view.study.adaptive.generation != generation
            {
                return;
            }
            let adaptive = &mut view.study.adaptive;
            let Some(Ok(proof)) = &adaptive.result else
            {
                return;
            };
            let seed = project.desktop_adaptive_seed(id).map_err(|error| error.to_string()).and_then(|seed|
            {
                if identity(&proof["study_id"]) != Some(id) || proof["assessment"] != seed["assessment"]
                    || proof["assessment"] != view.study.report["assessment_artifact"]
                {
                    return Err("선택한 전계 판정이 바뀌었습니다. 연구를 다시 여세요.".into());
                }
                Ok(seed)
            });
            adaptive.generation = Uuid::new_v4();
            match seed
            {
                Ok(seed) =>
                {
                    let draft = Draft::new(id, seed, window, cx);
                    draft.inputs[0].handle(cx).focus(window, cx);
                    adaptive.draft = Some(draft);
                }
                Err(message) =>
                {
                    adaptive.result = Some(Err(message));
                    adaptive.heading.handle().focus(window, cx);
                }
            }
            cx.notify();
        });
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Action
{
    Review,
    Edit,
    Publish,
    Cancel,
    Stay,
    Discard,
    Escape,
}

impl Action
{
    /// @brief 화면을 떠난 뒤 도착한 실행 요청을 무시하고 Esc는 한 단계씩 돌아간다.
    pub(super) fn resolve(self, closing: bool, reviewing: bool) -> Option<Self>
    {
        match (closing, reviewing, self)
        {
            (true, _, Self::Escape) => Some(Self::Stay),
            (true, _, Self::Stay | Self::Discard) => Some(self),
            (false, true, Self::Escape) => Some(Self::Edit),
            (false, false, Self::Escape) => Some(Self::Cancel),
            (false, _, Self::Cancel) | (false, true, Self::Edit | Self::Publish)
                | (false, false, Self::Review) => Some(self),
            _ => None,
        }
    }

    /// @brief 편집 단계가 달라지면 이전 단추가 같은 연구를 다시 등록할 수 없게 한다.
    pub(super) fn dispatch(
        self, frame: Uuid, workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>,
    )
    {
        let close = workspace.edit_results(|view, project|
        {
            let Some(current) = &view.study.adaptive.draft else
            {
                return false;
            };
            if current.frame != frame
            {
                return false;
            }
            let Some(action) = self.resolve(current.closing.is_some(), current.review.is_some()) else
            {
                return false;
            };
            let mut draft = view.study.adaptive.draft.take().unwrap();
            draft.frame = Uuid::new_v4();
            match action
            {
                Self::Review => draft.check(window, cx),
                Self::Edit =>
                {
                    draft.review = None;
                    draft.error = None;
                    draft.inputs[0].handle(cx).focus(window, cx);
                }
                Self::Publish =>
                {
                    match draft.publish(view, project, cx)
                    {
                        Ok(id) =>
                        {
                            view.study.selected = Some(Selection::Native(id));
                            view.study.list(project);
                            view.study.overview.handle().focus(window, cx);
                            return false;
                        }
                        Err(message) =>
                        {
                            draft.error = Some(message);
                            draft.edit.focus(window, cx);
                        }
                    }
                }
                Self::Stay =>
                {
                    draft.closing = None;
                    draft.origin.take().unwrap_or_else(|| draft.cancel.clone()).focus(window, cx);
                }
                Self::Cancel | Self::Discard =>
                {
                    if action == Self::Discard || !draft.ask_to_discard(false, window, cx)
                    {
                        view.study.adaptive.create.handle().focus(window, cx);
                        return draft.closing == Some(true);
                    }
                }
                Self::Escape => unreachable!(),
            }
            view.study.adaptive.draft = Some(draft);
            false
        });
        cx.notify();
        if close == Some(true) && workspace.prepare_window_close(window, cx)
        {
            window.remove_window();
        }
    }
}

impl Draft
{
    /// @brief 검토 단계에 들어갈 때만 요청 식별자를 발급하고 입력 오류는 그 자리에서 고친다.
    fn check(&mut self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let checked = self.read(cx).and_then(|entered|
        {
            let values = Values::parse(&entered)?;
            Ok(Review { entered, values, command: Uuid::new_v4() })
        });
        match checked
        {
            Ok(review) =>
            {
                self.review = Some(review);
                self.error = None;
                self.scroll.set_offset(Default::default());
                self.edit.focus(window, cx);
            }
            Err((index, message)) =>
            {
                self.error = Some(message);
                self.inputs[index].handle(cx).focus(window, cx);
            }
        }
    }

    /// @brief 현재 선택과 검토한 입력이 유지된 경우에만 등록하며 실패한 요청은 같은 키로 재시도한다.
    fn publish(&self, view: &ResultView, project: &mut Project, cx: &gpui::App) -> Result<Uuid, String>
    {
        let review = self.review.as_ref().ok_or("먼저 입력을 검토하세요.")?;
        if view.tab != Tab::Studies || view.study.selected != Some(Selection::Native(self.source))
            || view.study.report["assessment_artifact"] != self.seed["assessment"]
            || self.read(cx).as_ref().ok() != Some(&review.entered)
        {
            return Err("기준 연구나 입력이 바뀌었습니다. 다시 검토하세요.".into());
        }
        let receipt = project.publish_desktop_adaptive_study(
            &self.seed, &review.values.name, &review.values.limits, review.command,
        ).map_err(|error| error.to_string())?;
        identity(&receipt["study_id"]).ok_or_else(|| "등록한 연구의 식별자를 확인할 수 없습니다.".into())
    }
}
