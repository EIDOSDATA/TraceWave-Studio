//! @brief 미선택 결과의 단추를 현재 조회와 실제 해석 작업에 연결한다.

use super::{DesktopSolverAttempt, EmptyView, FocusTarget, Uuid, Workspace, attempt};
use gpui::{AccessibleAction, Context, Div, Stateful, Window, prelude::*};
use std::rc::Rc;

/// @brief 같은 위치와 같은 이름으로 다시 나타난 단추도 이전 조회와 구분한다.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Controls
{
    generation: Uuid,
    job: Option<(Uuid, Option<Uuid>)>,
}

impl EmptyView
{
    /// @brief 초점과 공개 자동화 ID를 보존하고 이전 화면의 조작만 만료한다.
    pub(in crate::result_view) fn renew_controls(&mut self)
    {
        self.generation = Uuid::new_v4();
    }

    /// @brief 조회에 실패하더라도 이전 목록의 완료 원본을 새 목록에서 열지 않는다.
    pub(in crate::result_view) fn begin_list(&mut self)
    {
        self.renew_controls();
        self.publication = None;
    }
}

impl Controls
{
    /// @brief 화면을 그린 시점의 작업과 입력 개정을 함께 보관한다.
    pub(super) fn new(generation: Uuid, job: Option<&DesktopSolverAttempt>) -> Self
    {
        Self { generation, job: job.map(|item| (item.job, item.revision)) }
    }

    /// @brief 접근성 경로에는 공개 명령 이름을 유지하고 프로젝트 정보는 넣지 않는다.
    pub(super) fn id(self) -> String
    {
        format!("result-empty-actions-{}", self.generation)
    }

    /// @brief 포인터와 접근성 실행 모두 보이는 단추와 현재 조회를 확인한 후에만 초점을 옮긴다.
    pub(super) fn bind(
        self, target: &FocusTarget, button: Stateful<Div>, cx: &mut Context<Workspace>,
        action: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    ) -> Div
    {
        let handle = target.handle();
        let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
        {
            let Some((view, project)) = workspace.visible_results() else
            {
                return;
            };
            if !handle.is_rendered(window) || !view.displayed_detail().is_null()
                || self != Self::new(view.empty.generation, attempt(project, view.scope).as_ref())
            {
                return;
            }
            action(workspace, window, cx);
        }));
        let click = activate.clone();
        target.track(button.on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx)))
    }
}
