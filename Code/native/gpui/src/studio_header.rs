//! @brief 프로젝트 상단의 제품명, 입력 메모와 창 명령을 같은 줄에 배치한다.

use gpui::{App, Context, Div, FontWeight, Stateful, Window, canvas, div, point, prelude::*, px, rems, rgb};

use crate::{MAIN_TITLE, Studio, button, preferences, workspace};
use crate::preferences::SystemColors;

/// @brief 시작 화면과 분리 창의 바깥 여백은 그대로 두고 열린 프로젝트의 작업 공간을 넓힌다.
pub(super) fn project_panel(view: Div, cx: &App) -> Div
{
    let colors = preferences::system_colors(preferences::current(cx));
    view.p(px(0.)).gap(px(6.))
        .bg(rgb(colors.map_or(0xf1f4f8, |colors| colors.background)))
        .text_color(rgb(colors.map_or(0x20344c, |colors| colors.foreground)))
}

/// @brief 글꼴의 기호 지원과 무관하게 전기 신호의 궤적을 선분으로 그린다.
fn wordmark(colors: Option<SystemColors>) -> Div
{
    let background = colors.map_or(0x1464ce, |colors| colors.selection);
    let ink = colors.map_or(0xffffff, |colors| colors.selection_text);
    let mark = canvas(|_, _, _| (), move |bounds, _, window, _|
    {
        let path = [(3., 13.), (7., 13.), (11., 5.), (15., 19.), (18., 11.), (21., 11.)];
        let points = path.into_iter().map(|(x, y)| point(bounds.left() + px(x), bounds.top() + px(y)));
        workspace::stroke(window, points, px(1.8), rgb(ink).into());
    });
    div().flex().items_center().flex_none().gap(px(8.)).whitespace_nowrap()
        .child(div().size(px(24.)).rounded(px(4.)).bg(rgb(background)).child(mark.size_full()))
        .child(div().text_size(rems(15. / 16.)).font_weight(FontWeight::BOLD).child(MAIN_TITLE))
}

/// @brief 명령 찾기의 돋보기를 실제 단추 글자색과 같은 선으로 그린다.
fn search_mark(color: u32) -> impl IntoElement
{
    canvas(|_, _, _| (), move |bounds, _, window, _|
    {
        let at = |x, y| point(bounds.left() + px(x), bounds.top() + px(y));
        let ring = (0..=24).map(|index|
        {
            let angle = std::f32::consts::TAU * index as f32 / 24.;
            at(6. + 4.5 * angle.cos(), 6. + 4.5 * angle.sin())
        });
        workspace::stroke(window, ring, px(1.5), rgb(color).into());
        workspace::stroke(window, [at(9., 9.), at(13.5, 13.5)].into_iter(), px(1.5), rgb(color).into());
    }).size(px(15.)).flex_none()
}

/// @brief 좁은 도구 표시에서도 접근성 이름과 키보드 순서를 유지한다.
fn project_action(id: &'static str, title: &'static str, order: isize, colors: Option<SystemColors>) -> Stateful<Div>
{
    let command = id == "open-commands";
    let caption = match id
    {
        "open-note" => "분리 메모",
        "open-environment" => "환경 진단",
        _ => title,
    };
    let ink = colors.map_or(if command { 0x1464ce } else { 0x20344c }, |colors| colors.foreground);
    let edge = colors.map_or(if command { 0xb6cff1 } else { 0xffffff }, |colors| colors.foreground);
    let background = colors.map_or(if command { 0xeff6ff } else { 0xffffff }, |colors| colors.background);
    let focus = colors.map_or(0x1464ce, |colors| colors.selection);
    workspace::control_frame_base(id, title, order)
        .flex().flex_none().items_center().whitespace_nowrap().gap(px(6.))
        .px(px(8.)).py(px(4.)).border_1().border_color(rgb(edge))
        .bg(rgb(background)).text_color(rgb(ink))
        .hover(move |style| style.bg(rgb(colors.map_or(0xe1eeff, |colors| colors.background)))
            .border_color(rgb(focus)))
        .focus(move |style| style.border_color(rgb(focus)))
        .when(command, |control| control.child(search_mark(ink)))
        .child(caption)
}

impl Studio
{
    /// @brief 시작 화면과 프로젝트 화면에서 동일한 창 열기와 초점 복귀 경로를 쓴다.
    fn header_tools(&self, cx: &mut Context<Self>) -> Div
    {
        let project = self.workspace.is_some();
        let colors = preferences::system_colors(preferences::current(cx));
        let tool = |id, title, order|
        {
            if project
            {
                project_action(id, title, order, colors)
            }
            else
            {
                workspace::control(id, title, order)
            }
        };
        let detach = if project
        {
            tool("open-note", "분리 메모 열기", 1).track_focus(&self.open_button)
        }
        else
        {
            button("open-note", "분리 메모 열기", &self.open_button)
        };
        div().flex().flex_wrap().items_center().gap_2().track_focus(&self.toolbar_focus)
            .when(project, |row| row.justify_end().gap(px(4.)).text_size(rems(13. / 16.)).line_height(rems(20. / 16.)))
            .child(detach.on_click(cx.listener(Self::open_note)))
            .when(self.catalog_path.is_some(), |row| row.child(tool("open-catalog", "제조업체 자료", 2)
                .on_click(cx.listener(Self::open_catalog))))
            .child(tool("open-environment", "환경 / 진단", 15).track_focus(&self.environment_button)
                .on_click(cx.listener(|studio, _, _, cx| studio.show_environment(cx))))
            .child(tool("open-preferences", "환경설정", 15).track_focus(&self.preferences_button)
                .on_click(cx.listener(|studio, _, _, cx| studio.show_preferences(cx))))
            .child(tool("open-commands", "명령 찾기", 15).track_focus(&self.command_button)
                .on_click(cx.listener(|studio, _, window, cx| studio.open_command_palette(window, cx))))
    }

    /// @brief 작업 영역이 좁아지면 메모의 입력 폭을 지키고 명령 단추를 다음 줄에 둔다.
    pub(super) fn header(&self, window: &Window, cx: &mut Context<Self>) -> Div
    {
        let width = window.viewport_size().width;
        if self.workspace.is_none()
        {
            let compact = width < px(780.);
            return div().w_full().flex().flex_none().gap_3()
                .when(compact, |row| row.flex_col())
                .when(!compact, |row| row.items_center())
                .child(div().min_w_0().when(compact, |note| note.w_full())
                    .when(!compact, |note| note.flex_1()).child(self.note.clone()))
                .child(self.header_tools(cx));
        }

        let settings = preferences::current(cx);
        let colors = preferences::system_colors(settings);
        let compact = width < px(if settings.larger_controls { 900. } else { 780. });
        let stacked = width < px(430.);
        let divider = colors.map_or(0xd0dae6, |colors| colors.foreground);
        let identity = div().flex().items_center().gap(px(14.))
            .when(compact, |row| row.w_full())
            .when(!compact, |row| row.flex_1().min_w_0())
            .when(stacked, |row| row.flex_col().items_start().gap(px(6.)))
            .child(wordmark(colors))
            .child(div().min_w_0()
                .when(stacked, |slot| slot.w_full())
                .when(!stacked, |slot| slot.flex_1().max_w(px(430.)).pl(px(14.)).border_l_1().border_color(rgb(divider)))
                .child(self.note.clone()));
        div().flex().flex_none().w_full().items_center().gap(px(12.))
            .px(px(12.)).py(px(7.)).bg(rgb(colors.map_or(0xffffff, |colors| colors.background)))
            .border_b_1().border_color(rgb(divider))
            .when(compact, |bar| bar.flex_col().items_end().gap(px(6.)))
            .child(identity)
            .child(self.header_tools(cx))
    }
}
