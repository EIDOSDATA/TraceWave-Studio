//! @brief 네이티브 작업자의 실제 연결 응답을 경로 편집과 기록 조회에서 분리한다.

use gpui::{Context, FocusHandle, ScrollHandle, Window};
use tracewave_core::{DesktopRuntimeCheck, DesktopRuntimePaths};

mod close;
mod components;
mod controls;
mod diagnosis;
mod layout;
mod paths;
mod probe;
#[cfg(test)]
mod tests;

pub(super) use close::allow_main_close;
pub(super) use paths::initialize_paths;
use diagnosis::{Outcome, Scope};

/// @brief 본체와 작업자 응답, 경로 초안, 선택한 검사 기록을 서로 다른 탭에서 다룬다.
#[derive(Clone, Copy, PartialEq)]
enum Section
{
    Components,
    Paths,
    Diagnosis,
}

const SECTIONS: [(Section, &str, &str); 3] = [
    (Section::Components, "구성 요소", "environment-components"),
    (Section::Paths, "경로와 연결", "environment-paths"),
    (Section::Diagnosis, "진단 기록", "environment-diagnosis"),
];

/// @brief 후보 검사가 최근 기록을 밀어내도 마지막 적용 경로의 실제 응답을 보관한다.
#[derive(Default)]
struct Applied
{
    last: Option<(DesktopRuntimePaths, DesktopRuntimeCheck)>,
    changed: bool,
}

impl Applied
{
    /// @brief 자동으로 찾은 실행 경로가 바뀌면 같은 위치에 돌아와도 이전 응답을 복원하지 않는다.
    fn expire(&mut self)
    {
        self.last = None;
        self.changed = true;
    }

    /// @brief 같은 파일을 후보로 검사했더라도 저장에 성공하기 전에는 적용 상태를 바꾸지 않는다.
    fn record(&mut self, paths: &DesktopRuntimePaths, check: &DesktopRuntimeCheck, outcome: &Outcome)
    {
        if matches!(outcome, Outcome::Active | Outcome::Saved)
        {
            self.last = Some((paths.clone(), check.clone()));
            self.changed = false;
        }
    }

    /// @brief 경로가 달라졌다면 이전 실행 파일의 상태를 재사용하지 않는다.
    fn response(&self, paths: &DesktopRuntimePaths) -> Option<&DesktopRuntimeCheck>
    {
        self.last.as_ref().filter(|(checked, _)| checked == paths).map(|(_, result)| result)
    }
}

pub(super) struct EnvironmentView
{
    paths: DesktopRuntimePaths,
    applied: Applied,
    diagnosis: diagnosis::View,
    diagnosis_controls: diagnosis::Controls,
    runtime: paths::Editor,
    probe: probe::Probe,
    section: Section,
    check_focus: FocusHandle,
    tab_focus: [FocusHandle; 3],
    body_scroll: ScrollHandle,
}

impl EnvironmentView
{
    /// @brief 시작 화면과 본창, 독립 실행에서 검사 명령에 같은 초점을 제공한다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self
    {
        cx.observe_window_activation(window, |_, _, cx| cx.notify()).detach();
        let check_focus = cx.focus_handle().tab_index(1).tab_stop(true);
        check_focus.focus(window, cx);
        let body_scroll = ScrollHandle::new();
        Self
        {
            paths: DesktopRuntimePaths::read(),
            applied: Applied::default(),
            diagnosis: diagnosis::View::default(),
            diagnosis_controls: diagnosis::Controls::new(&body_scroll, window, cx),
            runtime: paths::Editor::new(&body_scroll, window, cx),
            probe: probe::Probe::new(),
            section: Section::Components,
            check_focus,
            tab_focus: std::array::from_fn(|index| cx.focus_handle().tab_index(2 + index as isize).tab_stop(true)),
            body_scroll,
        }
    }

    /// @brief 저장 전 재검사도 모든 시도와 실제 적용된 응답을 구분해서 기록한다.
    fn record(&mut self, paths: DesktopRuntimePaths, check: DesktopRuntimeCheck, outcome: Outcome)
    {
        let scope = outcome.scope();
        if matches!(scope, Scope::Active) && (self.probe.changed() || self.paths != paths)
        {
            self.applied.expire();
        }
        else
        {
            self.applied.record(&paths, &check, &outcome);
        }
        self.diagnosis.add(paths, check, outcome);
        self.diagnosis_controls.list_scroll.set_offset(Default::default());
        if matches!(scope, Scope::Candidate) && !self.probe.changed()
            && let Some(record) = self.diagnosis.latest()
        {
            self.runtime.remember(record);
        }
    }

    /// @brief 후보 검사 대상은 경로 탭에서 편집한 경우로만 한정한다.
    fn candidate(&self) -> bool
    {
        self.section == Section::Paths && self.runtime.dirty()
    }

    /// @brief 설정 저장과 파일 선택을 완료한 뒤 창을 닫는다.
    pub(super) fn can_close(&self) -> bool
    {
        self.probe.running.is_none() && !self.runtime.choosing() && !self.diagnosis.saving
    }
}
