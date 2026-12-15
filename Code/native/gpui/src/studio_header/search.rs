//! @brief 명령 찾기 위에 호출한 작업과 고정 도구를 읽기 전용으로 남긴다.

use super::{CATALOG_LABEL, ENVIRONMENT_LABEL, NOTE_LABEL, PREFERENCES_LABEL, SEARCH_LABEL, Studio,
    compact, preferences, search_mark, wordmark};
use gpui::{App, Div, FontWeight, Role, Window, div, prelude::*, px, rems, rgb};

impl Studio
{
    /// @brief 실제 도구나 메모 입력을 다시 연결하지 않아 검색 중에는 뒤쪽 명령에 초점이 가지 않는다.
    pub(crate) fn search_header(&self, window: &Window, cx: &App) -> Div
    {
        let colors = preferences::system_colors(preferences::current(cx));
        let paper = colors.map_or(0xffffff, |system| system.background);
        let ink = colors.map_or(0x20344c, |system| system.foreground);
        let muted = colors.map_or(0x5a6d83, |system| system.foreground);
        let line = colors.map_or(0xd5deea, |system| system.foreground);
        let accent = colors.map_or(0x1464ce, |system| system.selection);
        let selected = colors.map_or(0xffffff, |system| system.selection_text);
        let (project, task) = match &self.workspace
        {
            Some(workspace) => workspace.read(cx).command_location(),
            None => ("".into(), "시작 화면".to_owned()),
        };
        // @brief 고정 도구를 펼치기 전에 프로젝트명과 현재 편집 도구에 필요한 폭을 남긴다.
        let width = window.viewport_size().width;
        let brand = width >= px(620.);
        let show_tools = !compact(window, cx) && width >= window.rem_size() * 46.5;
        let task_label = format!("현재 작업 · {task}");
        let location = div().id("command-task").accessibility_id("command-task")
            .role(Role::Label).aria_label(task_label.clone()).aria_value(task_label)
            .flex_none().whitespace_nowrap().text_color(rgb(ink)).font_weight(FontWeight::SEMIBOLD)
            .child(task);
        let tools = div().id("command-tools").accessibility_id("command-tools")
            .role(Role::Label).aria_label("명령 찾기 사용 중").aria_value("명령 찾기 사용 중")
            .flex().flex_none()
            .items_center().whitespace_nowrap().gap(px(10.)).text_color(rgb(muted))
            .when(show_tools, |row| row
                .child(NOTE_LABEL)
                .child(CATALOG_LABEL)
                .child(ENVIRONMENT_LABEL)
                .child(PREFERENCES_LABEL))
            .child(div().flex().items_center().gap(px(6.)).px(px(7.)).py(px(2.)).rounded(px(3.))
                .bg(rgb(accent)).text_color(rgb(selected)).child(search_mark(selected)).child(SEARCH_LABEL));
        div().w_full().flex_none().flex().items_center().gap(px(10.)).px(px(12.)).py(px(4.))
            .text_size(rems(13. / 16.)).line_height(rems(20. / 16.))
            .bg(rgb(paper)).text_color(rgb(ink)).border_b_1().border_color(rgb(line))
            .when(brand, |bar| bar.child(wordmark(colors)))
            .child(location.when(brand, |label| label.pl_3().border_l_1().border_color(rgb(line))))
            .child(div().min_w_0().flex_1()
                .when(!project.is_empty(), |slot| slot.child(div().id("command-project")
                    .accessibility_id("command-project").role(Role::Label).aria_label(project.clone()).aria_value(project.clone())
                    .w_full().truncate().text_color(rgb(muted)).child(project))))
            .child(tools)
    }
}
