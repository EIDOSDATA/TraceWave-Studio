//! @brief Windows GPUI 본창과 최상위 분리 메모 창을 실행한다.

mod note;
mod studio_header;
mod tool_icons;
mod list_navigation;
mod scroll_target;
mod core_display;
mod board_scene;
mod viewport_zoom;
mod pointer_buttons;
mod orbit;
mod workspace;
mod output_view;
mod catalog_view;
mod result_view;
mod new_project;
mod recent_projects;
mod recovery;
mod environment;
mod preferences;
mod command_palette;

use gpui::{
    App, Bounds, Context, Entity, FocusHandle, KeyDownEvent, PathPromptOptions, SharedString, TitlebarOptions, Window,
    WindowBounds, WindowHandle, WindowOptions, div, prelude::*, px, rgb, size,
};
use note::Note;
use new_project::NewProject;
use recent_projects::RecentProjects;
use recovery::RecoveryView;
use std::path::{Path, PathBuf};
use workspace::Workspace;
use catalog_view::CatalogView;

const MAIN_TITLE: &str = "TraceWave Studio";
const NOTE_TITLE: &str = "TraceWave Studio · 분리 메모";
const CATALOG_TITLE: &str = "TraceWave Studio · 제조업체 자료";

struct Studio
{
    workspace: Option<Entity<Workspace>>,
    note: Entity<Note>,
    detached_note: Entity<Note>,
    detached: Option<WindowHandle<Detached>>,
    open_button: FocusHandle,
    project_button: FocusHandle,
    new_project_button: FocusHandle,
    new_project: Option<NewProject>,
    recent: RecentProjects,
    recovery: Option<RecoveryView>,
    authority: Option<recovery::EditAuthority>,
    recovery_button: FocusHandle,
    environment_button: FocusHandle,
    environment_window: Option<WindowHandle<environment::EnvironmentView>>,
    preferences_button: FocusHandle,
    preferences_window: Option<WindowHandle<preferences::PreferencesView>>,
    toolbar_focus: FocusHandle,
    command_button: FocusHandle,
    command_palette: Option<command_palette::Palette>,
    choosing_project: bool,
    catalog_path: Option<PathBuf>,
    catalog_window: Option<WindowHandle<CatalogView>>,
    error: Option<String>,
}

impl Studio
{
    /// @brief 분리 메모를 닫을 때 본창이 이미 활성 상태라면 두 번째 활성화와 합성 Alt 입력을 피한다.
    fn restore_note_focus(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.detached = None;
        self.note.read(cx).focus.clone().focus(window, cx);
        if cx.active_window() != Some(window.window_handle())
        {
            window.activate_window();
        }
        cx.notify();
    }

    /// @brief 본창의 메모, 도구와 현재 프로젝트 영역 사이에서 초점을 이동한다.
    fn focus_region(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let stroke = &event.keystroke;
        if !preferences::ShortcutCommand::Region.matches(preferences::current(cx).shortcuts, stroke)
        {
            return;
        }
        cx.stop_propagation();
        let note = self.note.read(cx).focus.clone();
        let region = if note.is_focused(window)
        {
            0
        }
        else if self.toolbar_focus.contains_focused(window,cx) || self.environment_button.is_focused(window)
        {
            1
        }
        else
        {
            2
        };
        let offset = if stroke.modifiers.shift {2} else {1};
        match (region + offset) % 3
        {
            0 => note.focus(window,cx),
            1 => self.preferences_button.focus(window,cx),
            _ =>
            {
                if let Some(workspace) = &self.workspace
                {
                    workspace.update(cx, |workspace, cx| workspace.focus_opened(window,cx));
                }
                else
                {
                    self.project_button.focus(window,cx);
                }
            }
        }
    }

    /// @brief 현재 프로젝트를 유지한 채 사용자별 환경설정을 편집한다.
    fn show_preferences(&mut self, cx: &mut Context<Self>)
    {
        if let Some(open) = self.preferences_window
        {
            if open.update(cx, |_, window, _| window.activate_window()).is_ok()
            {
                return;
            }
        }
        match open_preferences_window(cx)
        {
            Ok(window) =>
            {
                self.preferences_window = Some(window);
                self.error = None;
            }
            Err(error) => self.error = Some(format!("환경설정 창을 열 수 없습니다. {error}")),
        }
        cx.notify();
    }

    /// @brief 작업 중인 본창과 같은 실행 환경을 별도 창에서 확인한다.
    fn show_environment(&mut self, cx: &mut Context<Self>)
    {
        if let Some(open) = self.environment_window
        {
            if open.update(cx, |_, window, _| window.activate_window()).is_ok()
            {
                return;
            }
        }
        match open_environment_window(cx)
        {
            Ok(window) =>
            {
                self.environment_window = Some(window);
                self.error = None;
            }
            Err(error) => self.error = Some(format!("환경 진단 창을 열 수 없습니다. {error}")),
        }
        cx.notify();
    }

    /// @brief 같은 본창에서 저장 프로젝트의 상태와 출력 작업을 관찰한다.
    fn attach_workspace(&mut self, mut workspace: Workspace, window: &mut Window, cx: &mut Context<Self>) -> Entity<Workspace>
    {
        let workspace = cx.new(move |cx| {
            workspace.resume_output(window, cx);
            workspace.resume_solver_execution(cx);
            workspace
        });
        cx.observe(&workspace, |_, _, cx| cx.notify()).detach();
        self.workspace = Some(workspace.clone());
        if let Some(catalog) = self.catalog_window
        {
            let _ = catalog.update(cx, |view, _, cx| view.attach_project(workspace.clone(), cx));
        }
        workspace
    }

    /// @brief 시작 화면의 폴더 선택을 저장 개정의 검증과 본창 진입에 연결한다.
    fn choose_project(&mut self, _: &gpui::ClickEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.choosing_project || self.workspace.is_some()
        {
            return;
        }
        self.choosing_project = true;
        self.error = None;
        let prompt = if self.new_project.is_some()
        {
            "새 프로젝트를 만들 상위 폴더 선택"
        }
        else if let Some(recovery) = &self.recovery
        {
            recovery.picker_prompt()
        }
        else if self.recent.is_relocating()
        {
            "같은 프로젝트의 새 폴더 선택"
        }
        else
        {
            "저장 프로젝트 폴더 선택"
        };
        let focus = window.focused(cx).unwrap_or_else(|| self.project_button.clone());
        let picks_archive = self.recovery.as_ref().is_some_and(RecoveryView::picks_archive);
        let chooser = cx.prompt_for_paths(PathPromptOptions {
            files: picks_archive,
            directories: !picks_archive,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        cx.spawn_in(window, async move |entity, cx| {
            let chosen = match chooser.await
            {
                Ok(Ok(paths)) => Ok(paths.and_then(|paths| paths.into_iter().next())),
                Ok(Err(error)) => Err(format!("프로젝트 폴더를 선택할 수 없습니다. {error}")),
                Err(_) => Ok(None),
            };
            let _ = cx.update(|window, cx| {
                let _ = entity.update(cx, |studio, cx| studio.finish_project_selection(chosen, &focus, window, cx));
            });
        }).detach();
        cx.notify();
    }

    /// @brief 실패와 취소는 시작 화면으로 돌아오고 열기에 성공한 경우에만 설계 화면으로 진입한다.
    fn finish_project_selection(&mut self, chosen: Result<Option<PathBuf>, String>, focus: &FocusHandle,
        window: &mut Window, cx: &mut Context<Self>)
    {
        self.choosing_project = false;
        if let Some(draft) = &mut self.new_project
        {
            self.error = draft.finish_folder_selection(chosen, window, cx);
            cx.notify();
            return;
        }
        if self.recovery.is_some()
        {
            self.read_recovery_selection(chosen, focus, window, cx);
            return;
        }
        if self.recent.is_relocating()
        {
            self.finish_recent_relocation(chosen, focus, window, cx);
            return;
        }
        match chosen
        {
            Ok(Some(path)) =>
            {
                if let Err(error) = self.open_selected_project(&path, window, cx)
                {
                    self.error = Some(error);
                    focus.focus(window, cx);
                }
            }
            Ok(None) => focus.focus(window, cx),
            Err(error) =>
            {
                self.error = Some(error);
                focus.focus(window, cx);
            }
        }
        cx.notify();
    }

    /// @brief 새로 만들거나 직접 선택한 저장 프로젝트를 같은 경로로 열고 초점을 연결한다.
    fn open_selected_project(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String>
    {
        let workspace = Workspace::open(path, None).map_err(|error| project_open_error(path, error))?;
        self.activate_project_workspace(path, workspace, window, cx);
        Ok(())
    }

    fn activate_project_workspace(&mut self, path: &Path, workspace: Workspace, window: &mut Window, cx: &mut Context<Self>)
    {
        self.focus_project_workspace(workspace, window, cx);
        self.remember_recent_project(path, cx);
    }

    fn focus_project_workspace(&mut self, workspace: Workspace, window: &mut Window, cx: &mut Context<Self>)
    {
        self.attach_workspace(workspace, window, cx).update(cx, |workspace, cx| workspace.focus_opened(window, cx));
        self.error = None;
    }

    /// @brief 제조업체 원문을 별도 창에서 열고 현재 프로젝트의 검토에 연결한다.
    fn open_catalog(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(open) = self.catalog_window
        {
            if open.update(cx, |_, window, _| window.activate_window()).is_ok()
            {
                return;
            }
        }
        let path = self.catalog_path.clone();
        let workspace = self.workspace.clone();
        let bounds = Bounds::centered(None, size(px(880.), px(730.)), cx);
        match cx.open_window(window_options(CATALOG_TITLE, bounds), move |window, cx|
        {
            let view = cx.new(|cx| CatalogView::new(path.as_deref(), workspace, window, cx));
            let owner = view.downgrade();
            window.on_window_should_close(cx, move |window, cx|
            {
                owner.update(cx, |view, cx| view.can_close(window, cx)).unwrap_or(true)
            });
            view
        })
        {
            Ok(window) =>
            {
                self.catalog_window = Some(window);
                self.error = None;
            }
            Err(error) => self.error = Some(format!("제조업체 자료 창을 열 수 없습니다. {error}")),
        }
        cx.notify();
    }

    /// @brief 이미 열린 분리 창의 초점을 복원하거나 새 최상위 창을 연다.
    fn open_note(&mut self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(detached) = self.detached
        {
            if detached.update(cx, |view, window, cx| {
                view.note.read(cx).focus.clone().focus(window, cx);
                window.activate_window();
            }).is_ok()
            {
                return;
            }
        }
        let note = self.detached_note.clone();
        let bounds = Bounds::centered(None, size(px(430.), px(220.)), cx);
        match cx.open_window(window_options(NOTE_TITLE, bounds), move |window, cx| {
            note.read(cx).focus.clone().focus(window, cx);
            cx.new(|cx| {
                cx.observe_window_activation(window, |_, _, cx| cx.refresh_windows()).detach();
                Detached { note, close_button: cx.focus_handle().tab_index(1).tab_stop(true) }
            })
        })
        {
            Ok(window) =>
            {
                self.detached = Some(window);
                self.error = None;
            }
            Err(error) =>
            {
                self.error = Some(format!("분리 창을 열 수 없습니다. {error}"));
            }
        }
        cx.notify();
    }
}

impl Render for Studio
{
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement
    {
        preferences::scale(window,cx);
        let root = panel().capture_key_down(command_palette::guard_repeat);
        if self.workspace.is_none()
        {
            if self.command_palette.is_some() || self.authority.is_some() || self.recovery.is_some() || self.new_project.is_some()
            {
                self.recent.hide_listing();
            }
            else
            {
                self.recent.sync_focus(window);
            }
        }
        if let Some(palette) = &mut self.command_palette
        {
            palette.sync_focus(window, cx);
        }
        if let Some(palette) = &self.command_palette
        {
            return studio_header::project_panel(root, cx).gap_0()
                .child(self.search_header(window, cx))
                .child(palette.render(self, cx));
        }
        if let Some(view) = &self.authority
        {
            let compact = window.viewport_size().height < window.rem_size() * 48.;
            return root.items_center().justify_center().bg(rgb(0xe3e9f1))
                .when(compact, |root| root.p_1())
                .child(view.render(self.workspace.is_some(), compact, cx));
        }
        if let Some(recovery) = &self.recovery
        {
            return root.items_center().justify_center().bg(rgb(0xe3e9f1))
                .child(recovery.render(self.choosing_project, self.error.as_deref(), cx));
        }
        if let Some(draft) = &self.new_project
        {
            return root.items_center().justify_center().bg(rgb(0xe3e9f1))
                .child(draft.render(self.choosing_project, self.error.as_deref(), cx));
        }
        let modal = self.workspace.as_ref().is_some_and(|workspace| {
            let workspace = workspace.read(cx);
            workspace.pcb_import_is_open() || workspace.has_input_review()
        });
        let compact = studio_header::compact(window, cx);
        studio_header::project_panel(root, cx)
            .when(!modal, |view| view.on_key_down(cx.listener(Self::focus_region)))
            .when(!modal, |view| view.on_key_down(cx.listener(Self::open_palette_from_key)))
            .when(!modal, |view| view.child(self.header(window, cx)))
            .when(self.workspace.is_none(), |view| view
                .child(self.startup(compact, cx))
                .when(self.choosing_project, |view| view.child(div().id("project-picker-status")
                    .accessibility_id("project-picker-status").role(gpui::Role::Status)
                    .aria_label("폴더 선택 중").child("폴더 선택 중"))))
            .when_some(self.error.clone(), |view, error| {
                view.child(div().id("note-error").accessibility_id("note-error").role(gpui::Role::Alert)
                    .w_full().flex_none().text_sm().px_3().py_2().bg(rgb(0xfff2eb)).text_color(rgb(0x842b12))
                    .aria_label(error.clone()).child(error))
            })
            .when_some(self.workspace.clone(), |view, workspace| view.child(workspace))
    }
}

struct Detached
{
    note: Entity<Note>,
    close_button: FocusHandle,
}

impl Render for Detached
{
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement
    {
        preferences::scale(window,cx);
        let colors = preferences::system_colors(preferences::current(cx));
        let close = if let Some(palette) = colors
        {
            workspace::control_frame_base("close-note", "분리 메모 닫기", 1)
                .track_focus(&self.close_button).border_2().border_color(rgb(palette.foreground))
                .bg(rgb(palette.background)).text_color(rgb(palette.foreground))
                .hover(move |style| style.bg(rgb(palette.selection)).text_color(rgb(palette.selection_text)))
                .focus(move |style| style.underline().border_color(rgb(palette.focus_border())))
                .child("분리 메모 닫기")
        }
        else
        {
            button("close-note", "분리 메모 닫기", &self.close_button)
        };
        panel().p(px(14.)).gap(px(10.))
            .when_some(colors, |panel, colors| panel.bg(rgb(colors.background)).text_color(rgb(colors.foreground)))
            .child(self.note.clone())
            .child(close.on_click(|_, window, _| window.remove_window()))
    }
}

fn heading(id: &'static str, label: SharedString) -> impl IntoElement
{
    div().id(id).accessibility_id(id)
        .role(gpui::Role::Heading)
        .aria_level(1)
        .aria_label(label.clone())
        .text_size(gpui::rems(1.5))
        .child(label)
}

fn panel() -> gpui::Div
{
    div().size_full()
        .bg(rgb(0xf1f5f9))
        .text_color(rgb(0x152c40))
        .font_family("맑은 고딕")
        .flex()
        .flex_col()
        .items_start()
        .gap(px(18.))
        .p(px(24.))
        .on_key_down(tab_navigation)
}

fn tab_navigation(event: &KeyDownEvent, window: &mut Window, cx: &mut App)
{
    if event.keystroke.key == "tab"
    {
        if event.keystroke.modifiers.shift
        {
            window.focus_prev(cx);
        }
        else
        {
            window.focus_next(cx);
        }
        cx.stop_propagation();
    }
}

fn button(id: &'static str, label: &'static str, focus: &FocusHandle)
    -> gpui::Stateful<gpui::Div>
{
    div().id(id)
        .accessibility_id(id)
        .role(gpui::Role::Button)
        .aria_label(label)
        .track_focus(focus)
        .focus(|style| style.border_color(rgb(0xc57712)))
        .hover(|style| style.bg(rgb(0x183957)))
        .border_2()
        .border_color(rgb(0x234f75))
        .rounded(px(5.))
        .px(px(12.))
        .py(px(7.))
        .bg(rgb(0x234f75))
        .text_color(rgb(0xffffff))
        .cursor_pointer()
        .child(label)
}

fn window_options(title: &str, bounds: Bounds<gpui::Pixels>) -> WindowOptions
{
    WindowOptions {
        titlebar: Some(TitlebarOptions { title: Some(title.into()), ..Default::default() }),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        ..Default::default()
    }
}

/// @brief 폴더에 저장본이 없을 때 경로를 안내하고 코어 검증 오류를 보존한다.
fn project_open_error(path: &Path, error: tracewave_core::Error) -> String
{
    let path = recent_projects::abbreviated_path(path);
    if matches!(&error, tracewave_core::Error::Io(io) if io.kind() == std::io::ErrorKind::NotFound)
    {
        return format!("저장 프로젝트의 파일을 찾을 수 없습니다. 프로젝트 폴더를 다시 선택하세요.  {path}");
    }
    format!("프로젝트를 열 수 없습니다. {}  {path}", core_display::error(&error))
}

/// @brief 본창 메뉴와 독립 진단 진입점이 같은 환경 창을 사용한다.
fn open_environment_window(cx: &mut App) -> gpui::Result<WindowHandle<environment::EnvironmentView>>
{
    let bounds = Bounds::centered(None, size(px(750.), px(675.)), cx);
    cx.open_window(window_options("TraceWave Studio · 환경 진단", bounds), |window, cx| {
        let view = cx.new(|cx| environment::EnvironmentView::new(window, cx));
        let owner = view.downgrade();
        window.on_window_should_close(cx, move |window, cx|
        {
            owner.update(cx, |view, cx| view.request_environment_close(window, cx)).unwrap_or(true)
        });
        view
    })
}

/// @brief 본창과 독립 환경설정 진입점이 같은 설정 창을 사용한다.
fn open_preferences_window(cx: &mut App) -> gpui::Result<WindowHandle<preferences::PreferencesView>>
{
    let bounds = Bounds::centered(None, size(px(710.), px(580.)), cx);
    cx.open_window(window_options("TraceWave Studio · 환경설정", bounds), |window, cx| {
        let view = cx.new(|cx| preferences::PreferencesView::new(window, cx));
        let owner = view.downgrade();
        window.on_window_should_close(cx, move |window, cx|
        {
            owner.update(cx, |view, cx| view.request_close(window, cx)).unwrap_or(true)
        });
        view
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>>
{
    let mut arguments = std::env::args_os().skip(1);
    let path = arguments.next();
    let environment_only = path.as_deref().is_some_and(|arg| arg == "--environment");
    let preferences_only = path.as_deref().is_some_and(|arg| arg == "--preferences");
    let path = path.filter(|_| !environment_only && !preferences_only);
    let cad_manifest = arguments.next();
    let catalog_path = std::env::var_os("TRACEWAVE_CATALOG").map(PathBuf::from);
    environment::initialize_paths();
    let workspace = path.as_ref().map(|path| {
        Workspace::open(Path::new(path), cad_manifest.as_deref().map(Path::new))
    }).transpose()?;
    gpui_platform::application().run(move |cx| {
        preferences::initialize(cx);
        let standalone = if environment_only
        {
            Some(open_environment_window(cx).expect("GPUI 환경 진단 창을 열 수 없습니다.").window_id())
        }
        else if preferences_only
        {
            Some(open_preferences_window(cx).expect("GPUI 환경설정 창을 열 수 없습니다.").window_id())
        }
        else
        {
            None
        };
        if let Some(standalone) = standalone
        {
            cx.on_window_closed(move |cx, closed| {
                if standalone == closed
                {
                    cx.quit();
                }
            }).detach();
            return;
        }
        let window_size = cx.primary_display().map_or(size(px(1140.), px(810.)), |display| {
            let area = display.visible_bounds().size;
            size((area.width - px(48.)).clamp(px(320.), px(1640.)),
                (area.height - px(80.)).clamp(px(320.), px(1020.)))
        });
        let bounds = Bounds::centered(None, window_size, cx);
        let main = cx.open_window(window_options(MAIN_TITLE, bounds), move |window, cx| {
            let note = cx.new(|cx| Note::new("main-note", "작업 메모", cx));
            note.update(cx, |note, cx| note.dock_in_header(cx));
            note.read(cx).focus.clone().focus(window, cx);
            let detached_note = cx.new(|cx| Note::new("detached-note", "분리 창 메모", cx));
            cx.new(|cx| {
                cx.observe_window_activation(window, |_, _, cx| cx.refresh_windows()).detach();
                let mut studio = Studio {
                    workspace: None,
                    note,
                    detached_note,
                    detached: None,
                    open_button: cx.focus_handle().tab_index(1).tab_stop(true),
                    project_button: cx.focus_handle().tab_index(4).tab_stop(true),
                    new_project_button: cx.focus_handle().tab_index(3).tab_stop(true),
                    new_project: None,
                    recent: RecentProjects::new(cx),
                    recovery: None,
                    authority: None,
                    recovery_button: cx.focus_handle().tab_index(5).tab_stop(true),
                    environment_button: cx.focus_handle().tab_index(21).tab_stop(true),
                    environment_window: None,
                    preferences_button: cx.focus_handle().tab_index(22).tab_stop(true),
                    preferences_window: None,
                    toolbar_focus: cx.focus_handle(),
                    command_button: cx.focus_handle().tab_index(23).tab_stop(true),
                    command_palette: None,
                    choosing_project: false,
                    catalog_path,
                    catalog_window: None,
                    error: None,
                };
                if let Some(workspace) = workspace
                {
                    studio.attach_workspace(workspace, window, cx);
                    if let Some(path) = path.as_deref()
                    {
                        studio.remember_recent_project(Path::new(path), cx);
                    }
                }
                else
                {
                    studio.load_recent_projects(cx);
                }
                let owner = cx.weak_entity();
                window.on_window_should_close(cx, move |window, cx| {
                    owner.update(cx, |studio, cx| {
                        if studio.new_project.as_ref().is_some_and(NewProject::publishing)
                            || studio.recovery.as_ref().is_some_and(RecoveryView::publishing)
                        {
                            return false;
                        }
                        if !environment::allow_main_close(cx) || !preferences::allow_main_close(cx)
                        {
                            return false;
                        }
                        if let Some(catalog) = studio.catalog_window
                            && matches!(catalog.update(cx, |view, window, cx| view.can_close(window, cx)), Ok(false))
                        {
                            return false;
                        }
                        studio.close_command_palette(window,cx);
                        studio.close_edit_authority(window, cx);
                        studio.workspace.as_ref().is_none_or(|workspace| {
                            workspace.update(cx, |workspace, cx| workspace.prepare_window_close(window,cx))
                        })
                    }).unwrap_or(true)
                });
                studio
            })
        }).expect("GPUI 본창을 열 수 없습니다.");
        cx.on_window_closed(move |cx, closed| {
            if main.window_id() == closed
            {
                cx.quit();
                return;
            }
            let _ = main.update(cx, |view, window, cx| {
                if view.detached.is_some_and(|note| note.window_id() == closed)
                {
                    view.restore_note_focus(window, cx);
                }
                if view.catalog_window.is_some_and(|catalog| catalog.window_id() == closed)
                {
                    view.catalog_window = None;
                    view.note.read(cx).focus.clone().focus(window, cx);
                    window.activate_window();
                    cx.notify();
                }
                if view.environment_window.is_some_and(|environment| environment.window_id() == closed)
                {
                    view.environment_window = None;
                    Studio::restore_tool_focus(&view.environment_button, window, cx);
                }
                if view.preferences_window.is_some_and(|preferences| preferences.window_id() == closed)
                {
                    view.preferences_window = None;
                    Studio::restore_tool_focus(&view.preferences_button, window, cx);
                }
            });
        }).detach();
        cx.activate(true);
    });
    Ok(())
}
