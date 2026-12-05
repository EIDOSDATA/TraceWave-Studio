//! @brief Windows GPUI 본창과 최상위 분리 메모 창을 실행한다.

mod note;
mod board_scene;
mod orbit;
mod workspace;
mod output_view;
mod catalog_view;
mod result_view;

use gpui::{
    App, Bounds, Context, Entity, FocusHandle, KeyDownEvent, SharedString, TitlebarOptions, Window,
    WindowBounds, WindowHandle, WindowOptions, div, prelude::*, px, rgb, size,
};
use note::Note;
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
    catalog_path: Option<PathBuf>,
    catalog_window: Option<WindowHandle<CatalogView>>,
    error: Option<String>,
}

impl Studio
{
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
        let Some(path) = self.catalog_path.clone() else
        {
            return;
        };
        let workspace = self.workspace.clone();
        let bounds = Bounds::centered(None, size(px(880.), px(730.)), cx);
        match cx.open_window(window_options(CATALOG_TITLE, bounds), move |window, cx| {
            cx.new(|cx| CatalogView::new(&path, workspace, window, cx))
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
            cx.new(|cx| Detached { note, close_button: cx.focus_handle().tab_index(1).tab_stop(true) })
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement
    {
        let modal = self.workspace.as_ref().is_some_and(|workspace| workspace.read(cx).pcb_import_is_open());
        panel()
            .when(!modal, |view| view.child(self.note.clone())
                .child(button("open-note", "분리 메모 열기", &self.open_button).on_click(cx.listener(Self::open_note))))
            .when(!modal && self.catalog_path.is_some(), |view| {
                view.child(workspace::control("open-catalog", "제조업체 자료", 2)
                    .on_click(cx.listener(Self::open_catalog)))
            })
            .when_some(self.error.clone(), |view, error| {
                view.child(div().id("note-error").role(gpui::Role::Alert)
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
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement
    {
        panel()
            .child(self.note.clone())
            .child(button("close-note", "분리 메모 닫기", &self.close_button)
                .on_click(|_, window, _| window.remove_window()))
    }
}

fn heading(id: &'static str, label: SharedString) -> impl IntoElement
{
    div().id(id)
        .role(gpui::Role::Heading)
        .aria_level(1)
        .aria_label(label.clone())
        .text_size(px(24.))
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

fn main() -> Result<(), Box<dyn std::error::Error>>
{
    let mut arguments = std::env::args_os().skip(1);
    let path = arguments.next();
    let cad_manifest = arguments.next();
    let catalog_path = std::env::var_os("TRACEWAVE_CATALOG").map(PathBuf::from);
    let workspace = path.as_ref().map(|path| {
        Workspace::open(Path::new(path), cad_manifest.as_deref().map(Path::new))
    }).transpose()?;
    let window_size = if workspace.is_some()
    {
        size(px(1140.), px(810.))
    }
    else
    {
        size(px(620.), px(335.))
    };
    gpui_platform::application().run(move |cx| {
        let bounds = Bounds::centered(None, window_size, cx);
        let main = cx.open_window(window_options(MAIN_TITLE, bounds), move |window, cx| {
            let note = cx.new(|cx| Note::new("main-note", "작업 메모", cx));
            note.read(cx).focus.clone().focus(window, cx);
            let detached_note = cx.new(|cx| Note::new("detached-note", "분리 창 메모", cx));
            let workspace = workspace.map(|mut workspace| cx.new(|cx| {
                workspace.resume_output(cx);
                workspace
            }));
            cx.new(|cx| {
                if let Some(workspace) = &workspace
                {
                    cx.observe(workspace,|_,_,cx| cx.notify()).detach();
                }
                Studio {
                    workspace,
                    note,
                    detached_note,
                    detached: None,
                    open_button: cx.focus_handle().tab_index(1).tab_stop(true),
                    catalog_path,
                    catalog_window: None,
                    error: None,
                }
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
                    view.detached = None;
                    view.note.read(cx).focus.clone().focus(window, cx);
                    window.activate_window();
                    cx.notify();
                }
                if view.catalog_window.is_some_and(|catalog| catalog.window_id() == closed)
                {
                    view.catalog_window = None;
                    view.note.read(cx).focus.clone().focus(window, cx);
                    window.activate_window();
                    cx.notify();
                }
            });
        }).detach();
        cx.activate(true);
    });
    Ok(())
}
