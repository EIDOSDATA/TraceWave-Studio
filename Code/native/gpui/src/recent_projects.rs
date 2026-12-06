//! @brief 시작 화면에서 최근 프로젝트, 저장 개정과 경로 상태를 찾아 연다.

use gpui::{ClickEvent, Context, Div, FocusHandle, KeyboardButton, Role, Window, div, prelude::*, relative, rgb};
use std::path::{Path, PathBuf};
use tracewave_core::{DesktopRecentProject, DesktopRecentStatus};

use crate::{Studio, note::Note, project_open_error, workspace::{Workspace, control, named_control_frame, section_title}};

pub(super) struct RecentProjects
{
    settings: Option<PathBuf>,
    projects: Vec<DesktopRecentProject>,
    selected: Option<PathBuf>,
    relocation: Option<DesktopRecentProject>,
    search: gpui::Entity<Note>,
    loading: bool,
    error: Option<String>,
}

impl RecentProjects
{
    pub(super) fn new(cx: &mut Context<Studio>) -> Self
    {
        let search = cx.new(|cx| Note::new("recent-project-search", "프로젝트 이름 또는 경로 검색", cx).with_tab_index(6));
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        Self { settings: settings_directory(), projects: Vec::new(), selected: None, relocation: None, search, loading: false, error: None }
    }

    pub(super) fn is_relocating(&self) -> bool
    {
        self.relocation.is_some()
    }

    /// @brief 저장 원본에 기록된 개정 시각과 실제 폴더 상태를 행과 선택 문맥에 표시한다.
    pub(super) fn render(&self, cx: &mut Context<Studio>) -> Div
    {
        let query = self.search.read(cx).committed_value().unwrap_or_default().trim().to_lowercase();
        let matches = |project: &DesktopRecentProject| query.is_empty()
            || project.name.to_lowercase().contains(&query) || display_path(&project.path).to_lowercase().contains(&query);
        let rows = self.projects.iter().enumerate().filter(|(_, project)| matches(project));
        let selected = self.selected.as_ref().and_then(|path| self.projects.iter().find(|row| &row.path == path && matches(row)));
        let panel = div().w_full().flex_1().min_w_0().min_h_0().flex().flex_col().gap_2()
            .child(section_title("최근 프로젝트"))
            .child(self.search.clone())
            .when_some(self.error.clone(), |panel, error| panel.child(div().id("recent-project-error")
                .role(Role::Alert).aria_label(error.clone()).child(error)));
        if self.loading
        {
            return panel.child(status_label("최근 프로젝트 확인 중"));
        }
        if self.projects.is_empty()
        {
            return panel.child(status_label("최근에 연 프로젝트가 없습니다."));
        }
        let mut rows = rows.peekable();
        if rows.peek().is_none()
        {
            return panel.child(status_label("검색과 일치하는 최근 프로젝트가 없습니다."));
        }
        panel.child(div().id("recent-project-list").flex().flex_col().gap_1().min_h_0().overflow_y_scroll()
            .child(div().id("recent-project-columns").accessibility_id("recent-project-columns").role(Role::Group)
                .aria_label("프로젝트, 위치, 저장 개정 시각, 상태").px_2().py_1().bg(rgb(0xe8eff7))
                .child(columns("프로젝트", "위치", "저장 개정 시각", "상태")))
            .children(rows.map(|(index, project)| {
                let path = display_path(&project.path);
                let date = project.revision_time.as_deref().unwrap_or("기록 없음");
                let status = project_status(project.status);
                let active = self.selected.as_ref() == Some(&project.path);
                let name = format!("{} · {path} · {date} · {status}", project.name);
                let short_path = abbreviated_path(&project.path);
                let short_date = abbreviated_date(date);
                let target = project.path.clone();
                let missing = matches!(project.status, DesktopRecentStatus::Missing);
                named_control_frame(format!("recent-project-{index}"), name, 7 + index as isize)
                    .aria_selected(active).when(active, |button| button.bg(rgb(0xdceaf8)))
                    .child(columns(&project.name, &short_path, &short_date, status))
                    .on_click(cx.listener(move |studio, event: &ClickEvent, window, cx| {
                        studio.recent.selected = Some(target.clone());
                        let open = match event
                        {
                            ClickEvent::Keyboard(event) => event.button == KeyboardButton::Enter,
                            ClickEvent::Mouse(event) => event.up.click_count == 2,
                            _ => false,
                        };
                        if open && missing
                        {
                            studio.choose_recent_relocation(&target, event, window, cx);
                        }
                        else if open
                        {
                            studio.open_recent_project(&target, window, cx);
                        }
                        else
                        {
                            studio.error = None;
                            cx.notify();
                        }
                    }))
            })))
            .when_some(selected, |panel, project| {
                let open = if matches!(project.status, DesktopRecentStatus::Missing)
                {
                    let path = project.path.clone();
                    control("recent-project-locate", "이동한 폴더 찾기", 19)
                        .on_click(cx.listener(move |studio, event, window, cx|
                            studio.choose_recent_relocation(&path, event, window, cx)))
                }
                else
                {
                    let path = project.path.clone();
                    control("recent-project-open", "선택한 프로젝트 열기", 19)
                        .on_click(cx.listener(move |studio, _, window, cx| studio.open_recent_project(&path, window, cx)))
                };
                panel.child(div().w_full().flex().flex_col().gap_1().border_1().border_color(rgb(0xd0d8e3)).p_2()
                    .child(section_title("선택한 프로젝트"))
                    .child(div().child(format!("{} · 저장 개정 {}", project.name, project.saved_revision)))
                    .child(div().child(display_path(&project.path)))
                    .child(div().child(open)))
            })
    }
}

impl Studio
{
    /// @brief 시작 화면에 표시할 저장 원본은 백그라운드에서 읽고 해당 경로를 열지는 않는다.
    pub(super) fn load_recent_projects(&mut self, cx: &mut Context<Self>)
    {
        let Some(settings) = self.recent.settings.clone() else
        {
            return;
        };
        self.recent.loading = true;
        cx.spawn(async move |entity, cx| {
            let result = cx.background_executor().spawn(async move { DesktopRecentProject::load(&settings) }).await;
            let _ = entity.update(cx, |studio, cx| {
                studio.recent.loading = false;
                match result
                {
                    Ok(projects) => studio.recent.projects = projects,
                    Err(error) => studio.recent.error = Some(format!("최근 프로젝트를 읽을 수 없습니다. {error}")),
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

    fn open_recent_project(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.workspace.is_none() && !self.choosing_project && self.new_project.is_none() && self.recovery.is_none()
        {
            self.error = self.open_selected_project(path, window, cx).err();
            cx.notify();
        }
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
fn abbreviated_path(path: &Path) -> String
{
    match (path.parent().and_then(Path::file_name), path.file_name())
    {
        (Some(parent), Some(name)) => format!("…{}{}", std::path::MAIN_SEPARATOR, Path::new(parent).join(name).display()),
        _ => display_path(path),
    }
}

/// @brief UTC 시각은 열에서 분까지 보이고 접근성 이름에 원래 값을 남긴다.
fn abbreviated_date(value: &str) -> String
{
    if let Some(date) = value.strip_suffix('Z').and_then(|time| time.get(..16)).filter(|time| time.contains('T'))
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

fn columns(name: &str, path: &str, date: &str, status: &str) -> Div
{
    div().w_full().flex().items_start().gap_2().text_sm()
        .child(div().w(relative(0.25)).min_w_0().truncate().child(name.to_owned()))
        .child(div().w(relative(0.37)).min_w_0().truncate().child(path.to_owned()))
        .child(div().w(relative(0.22)).min_w_0().truncate().child(date.to_owned()))
        .child(div().flex_1().min_w_0().truncate().child(status.to_owned()))
}
