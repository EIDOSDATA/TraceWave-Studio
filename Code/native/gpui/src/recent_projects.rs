//! @brief 시작 화면에서 최근 프로젝트, 저장 개정과 경로 상태를 찾아 연다.

use gpui::{ClickEvent, Context, Div, FocusHandle, KeyboardButton, Role, Window, div, prelude::*, px, relative, rgb};
use std::path::{Path, PathBuf};
use tracewave_core::{DesktopRecentProject, DesktopRecentStatus};

use crate::{Studio, note::Note, project_open_error, workspace::{Workspace, control, named_control_frame, section_title}};

mod layout;
mod selection;
#[cfg(test)]
mod tests;

pub(super) struct RecentProjects
{
    settings: Option<PathBuf>,
    focus: selection::Rows,
    view: selection::Listing,
    projects: Vec<DesktopRecentProject>,
    selected: Option<PathBuf>,
    relocation: Option<DesktopRecentProject>,
    search: gpui::Entity<Note>,
    loading: bool,
    error: Option<String>,
}

impl RecentProjects
{
    /// @brief 시작 화면의 선택 상태와 키보드 초점을 프로젝트 편집 상태에서 분리한다.
    pub(super) fn new(cx: &mut Context<Studio>) -> Self
    {
        let search = cx.new(|cx| Note::new("recent-project-search", "프로젝트 이름 또는 경로 검색", cx).with_tab_index(6));
        search.update(cx, |note, cx| note.dock_in_header(cx));
        cx.observe(&search, |studio, search, cx|
        {
            studio.recent.view.commit_query(search.read(cx).committed_value());
            cx.notify();
        }).detach();
        let focus = selection::Rows::new(cx);
        Self {
            focus, view: selection::Listing::default(), settings: settings_directory(), projects: Vec::new(),
            selected: None, relocation: None, search, loading: false, error: None,
        }
    }

    pub(super) fn is_relocating(&self) -> bool
    {
        self.relocation.is_some()
    }

}

impl Studio
{
    /// @brief 시작 화면에 표시할 저장 원본은 백그라운드에서 읽고 해당 경로를 열지는 않는다.
    pub(super) fn load_recent_projects(&mut self, cx: &mut Context<Self>)
    {
        if self.recent.loading || self.workspace.is_some() || self.choosing_project
        {
            return;
        }
        let Some(settings) = self.recent.settings.clone() else
        {
            self.recent.error = Some("사용자 상태 폴더가 없어 최근 목록을 읽을 수 없습니다.".to_owned());
            cx.notify();
            return;
        };
        self.recent.hide_listing();
        self.recent.loading = true;
        self.recent.error = None;
        cx.notify();
        cx.spawn(async move |entity, cx| {
            let result = cx.background_executor().spawn(async move { DesktopRecentProject::load(&settings) }).await;
            let _ = entity.update(cx, |studio, cx| {
                studio.recent.loading = false;
                match result
                {
                    Ok(projects) =>
                    {
                        let selected = studio.recent.selected.as_ref().filter(|path|
                            projects.iter().any(|item| &item.path == *path)).cloned();
                        studio.recent.selected = selected.or_else(|| projects.first().map(|item| item.path.clone()));
                        studio.recent.projects = projects;
                    }
                    Err(error) =>
                    {
                        studio.recent.projects.clear();
                        studio.recent.selected = None;
                        studio.recent.error = Some(format!("최근 프로젝트를 읽을 수 없습니다. {error}"));
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    /// @brief 프로젝트가 열린 뒤에만 앱의 로컬 최근 경로를 기록한다.
    pub(super) fn remember_recent_project(&mut self, project: &Path, cx: &mut Context<Self>)
    {
        self.remember_recent_location(project, None, cx);
    }

    fn remember_recent_location(&mut self, project: &Path, previous: Option<DesktopRecentProject>, cx: &mut Context<Self>)
    {
        let Some(settings) = self.recent.settings.clone() else
        {
            return;
        };
        let project = project.to_owned();
        cx.spawn(async move |entity, cx| {
            let result = cx.background_executor().spawn(async move {
                match previous
                {
                    Some(entry) => entry.remember_relocated(&settings, &project),
                    None => DesktopRecentProject::remember(&settings, &project),
                }
            }).await;
            if let Err(error) = result
            {
                let _ = entity.update(cx, |studio, cx| {
                    studio.error = Some(format!("최근 프로젝트를 기록할 수 없습니다. {error}"));
                    cx.notify();
                });
            }
        }).detach();
    }

    /// @brief 선택한 최근 항목을 폴더 선택이 끝날 때까지 기억한다.
    fn choose_recent_relocation(&mut self, path: &Path, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.choosing_project || self.workspace.is_some()
        {
            return;
        }
        self.recent.relocation = self.recent.projects.iter().find(|item|
            item.path == path && matches!(item.status, DesktopRecentStatus::Missing)).cloned();
        if self.recent.is_relocating()
        {
            self.choose_project(event, window, cx);
        }
    }

    /// @brief 선택한 위치의 프로젝트가 맞는 경우에만 최근 경로를 바꾸고 작업 영역을 연다.
    pub(super) fn finish_recent_relocation(&mut self, selection: std::result::Result<Option<PathBuf>, String>,
        focus: &FocusHandle, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(previous) = self.recent.relocation.take() else
        {
            return;
        };
        match selection
        {
            Ok(Some(path)) =>
            {
                match previous.open_relocated(&path).and_then(|project| Workspace::from_project(project, None))
                {
                    Ok(workspace) =>
                    {
                        self.focus_project_workspace(workspace, window, cx);
                        self.remember_recent_location(&path, Some(previous), cx);
                    }
                    Err(error) =>
                    {
                        self.error = Some(project_open_error(&path, error));
                        focus.focus(window, cx);
                    }
                }
            }
            other =>
            {
                self.error = other.err();
                focus.focus(window, cx);
            }
        }
        cx.notify();
    }

    /// @brief 목록을 표시한 뒤 같은 위치에 다른 설계가 놓여도 선택 당시의 소유 프로젝트와 개정을 대조한다.
    fn open_recent_project(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.workspace.is_some() || self.choosing_project || self.new_project.is_some()
            || self.recovery.is_some() || self.recent.loading
        {
            return;
        }
        let Some(entry) = self.recent.projects.iter().find(|item| item.path == path) else
        {
            return;
        };
        match entry.open_relocated(path).and_then(|project| Workspace::from_project(project, None))
        {
            Ok(workspace) => self.activate_project_workspace(path, workspace, window, cx),
            Err(error) => self.error = Some(project_open_error(path, error)),
        }
        cx.notify();
    }
}

/// @brief 운영체제의 사용자 상태 위치를 쓰고 검수나 동시 설치의 별도 위치도 허용한다.
pub(super) fn settings_directory() -> Option<PathBuf>
{
    if let Some(path) = std::env::var_os("TRACEWAVE_STUDIO_STATE_DIR").filter(|value| !value.is_empty())
    {
        return Some(PathBuf::from(path));
    }
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME").map(|path| PathBuf::from(path).join("Library/Application Support"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let base = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|path| PathBuf::from(path).join(".local/state")));
    base.map(|path| path.join("TraceWave Studio"))
}

pub(super) fn display_path(path: &Path) -> String
{
    let display = path.display().to_string();
    if let Some(unc) = display.strip_prefix(r"\\?\UNC\")
    {
        return format!(r"\\{unc}");
    }
    display.strip_prefix(r"\\?\").unwrap_or(&display).to_owned()
}

/// @brief 목록에서는 위치를 구별할 수 있는 마지막 두 구성 요소를 우선 보인다.
pub(super) fn abbreviated_path(path: &Path) -> String
{
    match (path.parent().and_then(Path::file_name), path.file_name())
    {
        (Some(parent), Some(name)) => format!("…{}{}", std::path::MAIN_SEPARATOR, Path::new(parent).join(name).display()),
        _ => display_path(path),
    }
}

/// @brief UTC를 나타내는 두 표기는 분까지 보이고 다른 시차와 원문은 그대로 둔다.
fn abbreviated_date(value: &str) -> String
{
    let utc = value.strip_suffix('Z').or_else(|| value.strip_suffix("+00:00"));
    if let Some(date) = utc.and_then(|time| time.get(..16))
        && date.as_bytes()[10] == b'T'
    {
        return format!("{} UTC", date.replace('T', " "));
    }
    value.to_owned()
}

fn project_status(status: DesktopRecentStatus) -> &'static str
{
    match status
    {
        DesktopRecentStatus::Available => "저장본 확인",
        DesktopRecentStatus::Locked => "쓰기 잠금",
        DesktopRecentStatus::Missing => "경로 확인 필요",
        DesktopRecentStatus::Invalid => "저장본 확인 필요",
    }
}

fn status_label(text: &'static str) -> gpui::Stateful<Div>
{
    div().id("recent-project-status").accessibility_id("recent-project-status")
        .role(Role::Status).aria_label(text).child(text)
}
