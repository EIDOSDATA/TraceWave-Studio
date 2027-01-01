//! @brief 같은 원문을 다시 열어도 이전 포트 조작과 등록 요청을 새 초안에서 실행하지 않는다.

use super::{FocusHandle, ImportView, Project, ReviewState, Tab, Uuid, Window, Workspace, navigation};
use crate::result_view::ResultView;
use gpui::{Context, Div, Stateful};

/// @brief 파일 포트가 같아도 급전과 기준면의 출처가 바뀌면 단추의 의미가 달라진다.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Editing
{
    Port
    {
        index: usize,
        feed: Option<Uuid>,
        use_design: bool,
        rejected: bool,
    },
    Columns(Uuid),
}

/// @brief 코어의 등록 명령은 그대로 두고 화면에서 달라지는 편집 위치와 오류 상태를 구분한다.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Target
{
    revision: Uuid,
    command: Option<Uuid>,
    channel: Option<[usize; 2]>,
    state: ReviewState,
    editing: Option<Editing>,
}

impl Target
{
    /// @brief 저장이나 재검토로 달라진 개정과 후보를 명령 실행 직전에도 대조한다.
    fn read(import: &ImportView, project: &Project) -> Self
    {
        Self
        {
            revision: project.head(),
            command: import.draft.as_ref().map(|draft| draft.command),
            channel: import.draft.as_ref().map(|draft| draft.channel),
            state: import.state(project),
            editing: import.port_editor.as_ref().map(|editor| editor.position())
                .or_else(|| import.csv_editor.as_ref().map(|editor| Editing::Columns(editor.generation))),
        }
    }
}

/// @brief 현재 초점을 유지하는 동안에만 같은 접근성 경로로 단추를 노출한다.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Visit
{
    target: Option<Target>,
    generation: Uuid,
}

impl ResultView
{
    /// @brief 다른 탭에서 돌아오거나 편집기를 다시 연 경우에는 이전 화면의 명령을 만료한다.
    pub(crate) fn prepare_import(&mut self, project: &Project, window: &Window)
    {
        self.measurement.prepare_record_visit(self.tab, window);
        if self.tab == Tab::Import && !self.measurement.has_import_draft()
        {
            let target = Target::read(&self.import, project);
            let visible = self.import.entry_handle().is_none_or(|handle| handle.is_rendered(window));
            self.import.visit.update(target, visible);
            self.import.prepare_jump(target.state == ReviewState::Ready);
        }
    }
}

impl Visit
{
    /// @brief 같은 포트에서 입력과 화면 배치만 바뀐 경우에는 보조 기술의 참조를 유지한다.
    fn update(&mut self, target: Target, visible: bool)
    {
        if self.target != Some(target) || !visible
        {
            self.target = Some(target);
            self.generation = Uuid::new_v4();
        }
    }

    /// @brief 공개 자동화 ID와 별개로 화면의 내부 부모 경로만 바꾼다.
    pub(super) fn id(self) -> String
    {
        format!("network-import-{}", self.generation)
    }

    /// @brief 화면 밖의 조작이나 한글 기준면 조합 중 들어온 명령으로 초안을 버리지 않는다.
    pub(super) fn active(self, workspace: &Workspace, window: &Window, cx: &Context<Workspace>) -> bool
    {
        let Some((view, project)) = workspace.visible_results() else
        {
            return false;
        };
        let import = &view.import;
        view.tab == Tab::Import && !view.measurement.has_import_draft()
            && self == import.visit && self.target == Some(Target::read(import, project))
            && import.entry_handle().is_some_and(|handle| handle.is_rendered(window))
            && !import.port_editor.as_ref().is_some_and(|editor| editor.composing(cx))
    }

    /// @brief 클릭과 Windows 접근성 실행에 같은 초안 확인을 적용한다.
    pub(super) fn invoke(
        self, button: Stateful<Div>, cx: &mut Context<Workspace>,
        action: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    ) -> Stateful<Div>
    {
        navigation::invoke(button, cx, move |workspace, window, cx|
        {
            if self.active(workspace, window, cx)
            {
                action(workspace, window, cx);
            }
        })
    }

    /// @brief 현재 화면에서 처리한 선택과 취소만 그 결과로 초점을 이동한다.
    pub(super) fn command(
        self, button: Stateful<Div>, cx: &mut Context<Workspace>,
        action: impl Fn(&mut ResultView, &Project) -> Option<FocusHandle> + 'static,
    ) -> Stateful<Div>
    {
        self.invoke(button, cx, move |workspace, window, cx|
        {
            if let Some(focus) = workspace.update_results(&action).flatten()
            {
                focus.focus(window, cx);
            }
            cx.notify();
        })
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 이전 명령을 구분할 때 입력 문자열 자체는 포함하지 않는다.
    fn port(index: usize, feed: Option<Uuid>, use_design: bool, rejected: bool) -> Option<Editing>
    {
        Some(Editing::Port { index, feed, use_design, rejected })
    }

    /// @brief 입력 도중에는 포트 단추를 유지하고 왕복과 중복 오류 복귀에서는 새 단추를 만든다.
    #[test]
    fn preserves_only_continuous_port_editing()
    {
        let mut target = Target
        {
            revision: Uuid::new_v4(),
            command: Some(Uuid::new_v4()),
            channel: Some([0, 0]),
            state: ReviewState::Editing,
            editing: port(0, None, false, false),
        };
        let mut visit = Visit::default();
        visit.update(target, false);
        let first = visit;
        visit.update(target, true);
        assert!(first == visit);
        target.editing = port(1, None, false, false);
        visit.update(target, true);
        target.editing = port(0, None, false, false);
        visit.update(target, true);
        assert_ne!(first.id(), visit.id());
        let before = visit;
        target.editing = port(0, None, false, true);
        visit.update(target, true);
        assert!(before != visit);
    }

    /// @brief 동일 포트의 연결과 기준면을 왕복해도 이전 선택 또는 열 대응으로 돌아가지 않는다.
    #[test]
    fn expires_same_port_toggles_and_column_changes()
    {
        let mut target = Target
        {
            revision: Uuid::new_v4(),
            command: Some(Uuid::new_v4()),
            channel: Some([0, 0]),
            state: ReviewState::Editing,
            editing: port(0, None, false, false),
        };
        let mut visit = Visit::default();
        visit.update(target, true);
        let feed = Some(Uuid::new_v4());
        let mut paths = std::collections::HashSet::from([visit.id()]);
        for editing in [
            port(0, feed, false, false),
            port(0, feed, true, false),
            port(0, feed, false, false),
            port(0, None, false, false),
            Some(Editing::Columns(Uuid::new_v4())),
            Some(Editing::Columns(Uuid::new_v4())),
        ]
        {
            target.editing = editing;
            visit.update(target, true);
            assert!(paths.insert(visit.id()));
            let continuous = visit;
            visit.update(target, true);
            assert!(continuous == visit);
        }
    }

    /// @brief S21에서 S12를 거쳐 같은 방향으로 돌아와도 이전 포트 단추는 다시 쓰지 않는다.
    #[test]
    fn channel_selection_expires_prior_port_buttons_in_both_directions()
    {
        let mut target = Target
        {
            revision: Uuid::new_v4(),
            command: Some(Uuid::new_v4()),
            channel: Some([1, 0]),
            state: ReviewState::Ready,
            editing: None,
        };
        let mut visit = Visit::default();
        visit.update(target, false);
        let first = visit;
        visit.update(target, true);
        assert_eq!(first.id(), visit.id());
        for channel in [[1, 1], [0, 1], [0, 0], [1, 0]]
        {
            let previous = visit;
            target.channel = Some(channel);
            visit.update(target, true);
            assert_ne!(previous.id(), visit.id());
            assert_ne!(first.id(), visit.id());
        }
    }

    /// @brief 같은 개정에서 다시 검토하거나 취소로 복귀한 뒤에는 이전 등록 명령을 받지 않는다.
    #[test]
    fn expires_previous_review_after_cancel_recheck_or_revision_change()
    {
        let mut target = Target
        {
            revision: Uuid::new_v4(),
            command: Some(Uuid::new_v4()),
            channel: Some([0, 0]),
            state: ReviewState::Ready,
            editing: None,
        };
        let mut visit = Visit::default();
        visit.update(target, false);
        let ready = visit;
        visit.update(target, false);
        assert_ne!(ready.id(), visit.id());
        let resumed = visit;
        target.command = Some(Uuid::new_v4());
        visit.update(target, true);
        assert_ne!(resumed.id(), visit.id());
        let reviewed = visit;
        target.revision = Uuid::new_v4();
        visit.update(target, true);
        assert_ne!(reviewed.id(), visit.id());
    }
}
