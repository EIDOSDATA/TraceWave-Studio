//! @brief 조회를 시작한 개정·조건과 화면에 제시한 작업에만 실행 명령을 연결한다.

use super::{Context, Evidence, History, Origin, Source, Uuid, Window, Workspace};
use crate::workspace::Pane;

/// @brief 같은 개정에서 다른 기록을 열거나 원래 기록으로 돌아와도 이전 명령과 구분한다.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Visit
{
    origin: Option<Origin>,
    generation: Uuid,
}

impl Visit
{
    /// @brief 조회 결과가 바뀔 때는 같은 작업의 재조회나 실패도 별개의 화면으로 취급한다.
    fn new(origin: Origin) -> Self
    {
        Self { origin: Some(origin), generation: Uuid::new_v4() }
    }

    /// @brief 계속 표시된 같은 범위에서만 보조 기술의 참조를 유지한다.
    fn update(&mut self, origin: Option<Origin>, visible: bool)
    {
        if !visible || self.origin != origin
        {
            *self = origin.map(Self::new).unwrap_or_default();
        }
    }

    /// @brief 공개 자동화 ID는 유지하고 조회별 부모 경로를 구분한다.
    pub(super) fn id(self) -> String
    {
        format!("solver-output-history-{}", self.generation)
    }

    /// @brief 다른 작업이나 확인창이 열린 뒤에는 이전 조회가 현재 선택을 바꾸지 못하게 한다.
    fn active(self, workspace: &Workspace, window: &Window) -> Option<Origin>
    {
        let origin = self.origin?;
        let view = workspace.conditions.as_ref()?;
        let history = &view.review_focus.history;
        if workspace.pane != Pane::Conditions || workspace.has_input_review()
            || workspace.project.saved_revision() != origin.0 || view.history_origin() != Some(origin)
            || history.visit != self || !history.queries[0].handle().is_rendered(window)
        {
            return None;
        }
        Some(origin)
    }

    /// @brief 현재 범위에서만 원문을 다시 읽고 이전 작업의 상세·이동 명령을 만료한다.
    pub(super) fn query(self, source: Source, workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let Some(origin) = self.active(workspace, window) else
        {
            return;
        };
        if let Some(view) = &mut workspace.conditions
        {
            let history = &mut view.review_focus.history;
            history.evidence = Some(Evidence::read(&workspace.project, origin, source));
            history.visit = Self::new(origin);
            history.heading.focus_after_layout(&workspace.scroll, window, cx);
            cx.notify();
        }
    }

    /// @brief 상세 열기는 현재 표시한 기록의 작업 ID와 명령의 대상이 일치할 때만 실행한다.
    pub(super) fn open(self, job: Uuid, workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let Some(origin) = self.active(workspace, window) else
        {
            return;
        };
        if let Some(history) = workspace.conditions.as_ref().map(|view| &view.review_focus.history)
            && history.jump.handle().is_rendered(window)
            && let Some(evidence) = &history.evidence
            && evidence.origin == origin
            && evidence.selected.as_ref().is_some_and(|item| item.job == job)
        {
            workspace.open_solver_job(job, window, cx);
        }
    }
}

impl History
{
    /// @brief 해석 조건 전환과 편집·작업 화면 복귀 시 이전 단추의 접근성 경로를 갱신한다.
    pub(in crate::workspace::solver_conditions) fn prepare(&mut self, origin: Option<Origin>, window: &Window)
    {
        let visible = self.queries[0].handle().is_rendered(window);
        self.visit.update(origin, visible);
    }
}

/// @brief 한 개정의 같은 조건에서 다른 기록을 조회하고 돌아와도 최초 명령은 만료한다.
#[test]
fn expires_commands_on_each_query_even_for_the_same_origin()
{
    let origin = (Uuid::new_v4(), None);
    let first = Visit::new(origin);
    let mut current = first;
    current.update(Some(origin), true);
    assert!(current == first);
    let next = Visit::new(origin);
    let back = Visit::new(origin);
    assert_ne!(first.id(), next.id());
    assert_ne!(first.id(), back.id());
}

/// @brief 편집과 확인창에서 돌아오거나 기준 조건을 바꾸면 과거 단추로 이동할 수 없다.
#[test]
fn expires_commands_when_hidden_or_another_condition_is_selected()
{
    let origin = (Uuid::new_v4(), Some(Uuid::new_v4()));
    let first = Visit::new(origin);
    let mut current = first;
    current.update(Some(origin), false);
    assert!(current != first);
    let resumed = current;
    current.update(Some((origin.0, Some(Uuid::new_v4()))), true);
    assert!(current != resumed);
    current.update(None, true);
    assert!(current.origin.is_none());
    current.update(Some(origin), true);
    assert!(current != first);
}
