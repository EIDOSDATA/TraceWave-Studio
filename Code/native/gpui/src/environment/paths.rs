//! @brief 적용 경로·명시 선택·검사 후보를 구별하고 실제 후보 검사 뒤에만 사용자 설정을 바꾼다.

use gpui::{Context, FocusHandle, ScrollAnchor, ScrollHandle, Window};
use std::path::PathBuf;
use tracewave_core::{DesktopRuntimeCheck, DesktopRuntimePaths};

use super::{EnvironmentView, Section, diagnosis::Record};
use crate::recent_projects::settings_directory;

mod actions;
mod notice;
mod panel;
mod save;
#[cfg(test)]
mod tests;

use notice::Notice;

/// @brief 저장한 사용자 경로로 본창이 새 작업을 시작하도록 설정한다.
pub(crate) fn initialize_paths()
{
    if let Some(directory) = settings_directory()
        && let Ok(paths) = DesktopRuntimePaths::read_saved(&directory)
    {
        paths.apply_to_desktop();
    }
}

/// @brief 자동 검색과 명시 선택이 같은 파일을 가리켜도 서로 다른 선택으로 구분한다.
struct Checked
{
    selection: DesktopRuntimePaths,
    effective: DesktopRuntimePaths,
    response: DesktopRuntimeCheck,
}

impl Checked
{
    /// @brief 사용자의 선택과 실제 검사 경로가 모두 같을 때만 해당 결과를 사용한다.
    fn matches(&self, selection: &DesktopRuntimePaths, effective: &DesktopRuntimePaths) -> bool
    {
        self.selection == *selection && self.effective == *effective
    }

    /// @brief 실제 경로가 달라졌거나 새로 지정한 작업자가 동일한 성공 응답을 주지 않은 경우를 구분한다.
    fn changed_workers(&self, saved: &DesktopRuntimePaths, effective: &DesktopRuntimePaths,
        current: &DesktopRuntimeCheck) -> Option<&'static str>
    {
        let draft = &self.selection;
        let cad = self.effective.cad != effective.cad
            || (draft.cad != saved.cad && draft.cad.is_some()
                && (current.cad.is_err() || self.response.cad != current.cad));
        let openems = self.effective.openems != effective.openems
            || (draft.openems != saved.openems && draft.openems.is_some()
                && (current.openems.is_err() || self.response.openems != current.openems));
        match (cad, openems)
        {
            (true, true) => Some("CAD와 openEMS"),
            (true, false) => Some("CAD"),
            (false, true) => Some("openEMS"),
            (false, false) => None,
        }
    }

    /// @brief 변경한 명시 경로가 모두 응답한 경우에만 저장 전 재검사를 허용한다.
    fn acceptable(&self, saved: &DesktopRuntimePaths, current: &DesktopRuntimeCheck) -> bool
    {
        self.selection != *saved && self.changed_workers(saved, &self.effective, current).is_none()
    }
}

pub(super) struct Editor
{
    directory: Option<PathBuf>,
    saved: Option<DesktopRuntimePaths>,
    pub(super) draft: DesktopRuntimePaths,
    pub(super) preview: DesktopRuntimePaths,
    checked: Option<Checked>,
    controls: [actions::Target; 4],
    columns: [ScrollAnchor; 2],
    last_worker: Worker,
    choosing: bool,
    notice: Notice,
}

#[derive(Clone, Copy)]
enum Worker
{
    Cad,
    OpenEms,
}

/// @brief 저장 거절과 편집 복귀에서 동일하게 변경한 실행 파일을 우선한다.
fn pending_worker(saved: &DesktopRuntimePaths, draft: &DesktopRuntimePaths, last: Worker) -> Option<Worker>
{
    match (saved.cad != draft.cad, saved.openems != draft.openems)
    {
        (true, false) => Some(Worker::Cad),
        (false, true) => Some(Worker::OpenEms),
        (true, true) => Some(last),
        (false, false) => None,
    }
}

/// @brief 실행 중 외부에서 바꾼 선택을 새 후보의 기준이나 적용된 경로로 오인하지 않는다.
fn editable_selection(active: &DesktopRuntimePaths, stored: Result<DesktopRuntimePaths, String>)
    -> Result<DesktopRuntimePaths, String>
{
    let saved = stored?;
    if *active != saved
    {
        return Err("다른 창에서 경로 설정이 바뀌었습니다. 현재 적용한 경로만 표시합니다.\n저장된 설정을 편집하려면 Studio를 다시 시작하십시오.".to_owned());
    }
    Ok(saved)
}

impl Editor
{
    /// @brief 설정 파일을 읽지 못하면 이전 설정을 빈 값으로 덮어쓰지 않는다.
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<EnvironmentView>) -> Self
    {
        let directory = settings_directory();
        let stored = directory.as_deref().ok_or_else(|| "사용자 상태 폴더를 확인하십시오.".to_owned())
            .and_then(|path| DesktopRuntimePaths::read_saved(path).map_err(|error| error.to_string()));
        let draft = DesktopRuntimePaths::desktop_selection();
        let (saved, notice) = match editable_selection(&draft, stored)
        {
            Ok(paths) => (Some(paths), Notice::Idle),
            Err(error) => (None, Notice::Failed(error)),
        };
        // 작업자별로 실행 파일 선택과 자동 검색 단추가 같은 선택 경로를 화면에 유지한다.
        let choices: [ScrollAnchor; 2] = std::array::from_fn(|_| ScrollAnchor::for_handle(scroll.clone()));
        Self
        {
            directory, saved, preview: draft.resolve(), draft, checked: None, choosing: false, notice,
            columns: std::array::from_fn(|_| ScrollAnchor::for_handle(scroll.clone())),
            last_worker: Worker::Cad,
            controls: std::array::from_fn(|index|
            {
                actions::Target::with_anchor(6 + index as isize, choices[index / 2].clone(), window, cx)
            }),
        }
    }

    /// @brief 두 경로를 모두 편집했으면 마지막으로 변경한 쪽, 하나만 다르면 그 작업자로 복귀한다.
    pub(super) fn pending_column(&self) -> Option<ScrollAnchor>
    {
        let saved = self.saved.as_ref()?;
        if matches!(self.notice, Notice::Failed(_) | Notice::ChangedElsewhere)
        {
            return None;
        }
        let worker = pending_worker(saved, &self.draft, self.last_worker)?;
        Some(self.columns[worker as usize].clone())
    }

    /// @brief 후보를 확인하는 동안에도 닫기 안내가 본문 위에 남게 한다.
    pub(super) fn reminder(&self) -> Option<&str>
    {
        match &self.notice
        {
            Notice::Status(message) if self.dirty() => Some(message),
            _ => None,
        }
    }

    /// @brief 공용 파일 선택창이 열려 있는지 확인한다.
    pub(super) fn choosing(&self) -> bool
    {
        self.choosing
    }

    /// @brief 실패 원인이 있다면 일반적인 닫기 안내로 덮지 않는다.
    pub(super) fn remind_before_close(&mut self)
    {
        if matches!(self.notice, Notice::Idle | Notice::Status(_))
        {
            self.notice = Notice::Status("경로 변경을 저장하거나 취소한 뒤 닫으십시오.".to_owned());
        }
    }

    /// @brief 프로젝트 편집값과 별개인 사용자 설정의 미적용 여부다.
    pub(super) fn dirty(&self) -> bool
    {
        self.saved.as_ref().is_some_and(|saved| *saved != self.draft)
    }

    /// @brief 경로 후보를 검사한 직후 해당 응답만 복사한다. 진단 기록의 선택은 별도로 보존한다.
    pub(super) fn remember(&mut self, record: &Record)
    {
        self.checked = Some(Checked
        {
            selection: self.draft.clone(),
            effective: record.paths.clone(),
            response: record.check.clone(),
        });
    }

    /// @brief 새 후보 검사 또는 선택 변경 직후에는 이전 응답의 저장 권한을 폐기한다.
    pub(super) fn invalidate(&mut self)
    {
        self.checked = None;
        self.notice.clear_transient();
    }

    /// @brief 여전히 동일한 선택과 실제 경로를 검사한 경우의 응답만 화면에 노출한다.
    pub(super) fn response(&self) -> Option<&DesktopRuntimeCheck>
    {
        let checked = self.checked.as_ref()?;
        checked.matches(&self.draft, &self.preview).then_some(&checked.response)
    }

    /// @brief 저장 기준을 읽지 못했거나 다른 창의 저장을 확인했다면 현재 후보만 비교한다.
    fn can_edit(&self) -> bool
    {
        self.saved.is_some() && self.notice.allows_edit()
    }

    /// @brief 과거 적용 검사나 저장 직전 실패한 재검사로 저장 동작을 활성화하지 않는다.
    fn can_save(&self) -> bool
    {
        let (Some(saved), Some(checked)) = (&self.saved, &self.checked) else
        {
            return false;
        };
        self.can_edit() && self.response().is_some_and(|response| checked.acceptable(saved, response))
    }
}

impl EnvironmentView
{
    /// @brief 작업을 시작할 때와 같은 탐색 순서로 확인하고 바뀐 경로의 검사 권한만 회수한다.
    pub(super) fn refresh_paths(&mut self) -> bool
    {
        let active = DesktopRuntimePaths::read();
        let changed = self.paths != active;
        let preview = self.runtime.draft.resolve();
        let updated = self.runtime.preview != preview;
        if changed
        {
            self.paths = active;
            self.applied.expire();
        }
        if updated
        {
            self.runtime.preview = preview;
            self.runtime.checked = None;
        }
        self.probe.observe_paths(changed, updated);
        changed || updated
    }

    /// @brief 미적용 안내로 높이가 달라진 다음 배치에서 현재 작업자의 경로와 검사 후보를 함께 노출한다.
    pub(super) fn reveal_candidate(&self, focus: FocusHandle, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(anchor) = self.runtime.pending_column() else
        {
            return;
        };
        let generation = self.probe.generation();
        cx.on_next_frame(window, move |view, window, cx|
        {
            if view.probe.generation() == generation && focus.is_focused(window)
            {
                anchor.scroll_to(window, cx);
                window.on_next_frame(|window, _| window.refresh());
            }
        });
    }

    /// @brief 현재 적용값과 진단 이력은 유지하고 미적용 경로가 있으면 해당 작업자를 보여 준다.
    pub(super) fn show_paths(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.select(Section::Paths as usize, window, cx);
    }

    /// @brief 미적용 경로만 폐기하고 이 창이 처음 읽거나 저장한 설정을 복원한다.
    pub(in crate::environment) fn cancel_paths(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.can_close() || !self.candidate()
        {
            return;
        }
        if let Some(saved) = &self.runtime.saved
        {
            self.runtime.draft = saved.clone();
            self.runtime.invalidate();
            if self.runtime.can_edit()
            {
                self.runtime.notice = Notice::Status("경로 변경을 취소했습니다. 적용한 설정을 유지합니다.".to_owned());
            }
            self.show_paths(window, cx);
        }
    }
}
