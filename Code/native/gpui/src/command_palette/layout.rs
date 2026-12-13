//! @brief 명령 검색과 선택 상태를 가운데에 두고 목록만 독립적으로 스크롤한다.

use super::{Item, Palette, Studio};
use crate::preferences::{self, ShortcutCommand};
use crate::workspace::{control_frame_base, label};
use gpui::{AccessibleAction, ClickEvent, Context, Div, FontWeight, KeyboardButton, Role, Stateful,
    div, prelude::*, px, relative, rgb};

/// @brief 같은 행에서 제목과 영역, 차단 사유를 읽을 수 있도록 열 폭을 일치시킨다.
fn columns(command: &str, area: &str, state: &str) -> Div
{
    div().w_full().flex().items_start().gap_2().text_sm()
        .child(div().w(relative(0.39)).min_w_0().child(command.to_owned()))
        .child(div().w(relative(0.21)).min_w_0().child(area.to_owned()))
        .child(div().flex_1().min_w_0().child(state.to_owned()))
}

/// @brief 기본 배색에서만 강조색을 쓰고 Windows 대비 모드에서는 시스템 색상 쌍을 유지한다.
#[derive(Clone, Copy)]
struct Colors
{
    paper: u32,
    ink: u32,
    border: u32,
    bar: u32,
    choice: u32,
    choice_ink: u32,
    accent: u32,
    accent_ink: u32,
}

impl Palette
{
    /// @brief 클릭은 선택, 두 번 클릭과 Enter 및 접근성 실행은 검사를 통과한 명령만 실행한다.
    fn row(&self, item: &'static Item, action: &str, order: usize, selected: bool,
        colors: Colors, cx: &mut Context<Studio>) -> Stateful<Div>
    {
        let command = item.command;
        let title = format!("{} · {} · {action}", item.title, item.area);
        let invoke = cx.listener(move |studio, _: &(), window, cx| studio.activate_row(command, true, window, cx));
        control_frame_base(item.id, title.clone(), 10 + order as isize)
            .track_focus(&self.row_focus[order].focus)
            .w_full().flex_none().rounded_none().border_1().border_color(rgb(colors.border)).px_3().py_2()
            .when(selected, |row| row.aria_label(format!("{title} · 선택됨"))
                .bg(rgb(colors.choice)).text_color(rgb(colors.choice_ink)))
            .focus(move |style| style.border_color(rgb(colors.accent)).underline())
            .hover(move |style| style.border_color(rgb(colors.accent)))
            .child(columns(item.title, item.area, action))
            .on_click(cx.listener(move |studio, event: &ClickEvent, window, cx|
            {
                let execute = match event
                {
                    ClickEvent::Keyboard(event) => event.button == KeyboardButton::Enter,
                    ClickEvent::Mouse(event) => event.up.click_count == 2,
                    _ => false,
                };
                studio.activate_row(command, execute, window, cx);
            }))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| invoke(&(), window, cx))
    }

    /// @brief 실행할 수 없는 항목도 사유를 표시하되 하단 실행 명령은 비활성으로 둔다.
    fn footer(&self, runnable: bool, colors: Colors, cx: &mut Context<Studio>) -> Div
    {
        let close = cx.listener(|studio, _: &(), window, cx| studio.close_command_palette(window, cx));
        let run = cx.listener(|studio, _: &(), window, cx| studio.run_palette_command(window, cx));
        let actions = div().flex().gap_2()
            .child(control_frame_base("command-close", "닫기", 31).child("닫기")
                .border_2().border_color(rgb(colors.border)).px_4().py_2()
                .focus(move |style| style.border_color(rgb(colors.accent)).underline())
                .hover(move |style| style.border_color(rgb(colors.accent)))
                .on_click(cx.listener(|studio, _, window, cx| studio.close_command_palette(window, cx)))
                .on_a11y_action(AccessibleAction::Click, move |_, window, cx| close(&(), window, cx)))
            .child(control_frame_base("command-run", "선택 명령 실행", 32).child("선택 명령 실행")
                .border_2().border_color(rgb(colors.border)).px_4().py_2()
                .when(!runnable, |button| button.tab_stop(false).cursor_default()
                    .aria_label("선택 명령 실행 · 사용 불가").bg(rgb(colors.bar)))
                .when(runnable, |button| button.bg(rgb(colors.accent)).text_color(rgb(colors.accent_ink))
                    .border_color(rgb(colors.accent))
                    .focus(move |style| style.border_color(rgb(colors.ink)).underline())
                    .hover(|style| style.underline())
                    .on_click(cx.listener(|studio, _, window, cx| studio.run_palette_command(window, cx)))
                    .on_a11y_action(AccessibleAction::Click, move |_, window, cx| run(&(), window, cx))));
        div().w_full().flex().flex_wrap().items_center().justify_between().gap_2().flex_none()
            .border_t_1().border_color(rgb(colors.border)).px_4().py_2()
            .child(label("command-keys", "위아래 방향키 선택 · Enter 실행 · Esc 닫기".to_owned()).text_color(rgb(colors.ink)))
            .child(actions)
    }

    /// @brief 검색 문맥과 호출 단축키를 표시하고 화면 크기에 맞춰 명령 목록의 높이를 조절한다.
    pub(crate) fn render(&self, studio: &Studio, cx: &mut Context<Studio>) -> Div
    {
        let settings = preferences::current(cx);
        let system = preferences::system_colors(settings);
        let colors = Colors
        {
            paper: system.map_or(0xffffff, |s| s.background),
            ink: system.map_or(0x20344c, |s| s.foreground),
            border: system.map_or(0xd5deea, |s| s.foreground),
            bar: system.map_or(0xf1f4f8, |s| s.background),
            choice: system.map_or(0xe3efff, |s| s.selection),
            choice_ink: system.map_or(0x114d94, |s| s.selection_text),
            accent: system.map_or(0x1464ce, |s| s.selection),
            accent_ink: system.map_or(0xffffff, |s| s.selection_text),
        };
        let shortcut = ShortcutCommand::Palette.shortcut(settings.shortcuts);
        let choices = self.choices(cx);
        let index = self.selected_index(&choices);
        let selected = choices.get(index);
        let (status, runnable) = selected.map_or_else(|| ("검색 결과 없음".to_owned(), false), |item|
        {
            let blocker = studio.command_blocker(item.command, cx);
            (format!("{} · {}", item.title, blocker.unwrap_or("실행 가능")), blocker.is_none())
        });
        let count = choices.len();
        let rows = choices.into_iter().enumerate().map(|(order, item)|
        {
            let action = studio.command_blocker(item.command, cx).unwrap_or("실행 가능");
            self.row(item, action, order, order == index, colors, cx)
        }).collect::<Vec<_>>();
        let context = studio.workspace.as_ref().map_or_else(|| "시작 화면 · 프로젝트 없음".to_owned(),
            |workspace| workspace.read(cx).command_context());
        let dialog = div().id("command-dialog").accessibility_id("command-dialog")
            .role(Role::Dialog).aria_label("명령 찾기").size_full().min_h_0().min_w_0()
            .max_w(px(980.)).max_h(px(650.)).flex().flex_col().gap_3()
            .bg(rgb(colors.paper)).text_color(rgb(colors.ink)).border_1().border_color(rgb(colors.border))
            .on_key_down(cx.listener(Studio::palette_key))
            .child(div().w_full().flex().justify_between().items_center().flex_none().px_4().py_2()
                .bg(rgb(colors.bar)).border_b_1().border_color(rgb(colors.border))
                .child(div().id("command-title").accessibility_id("command-title")
                    .role(Role::Heading).aria_level(1).aria_label("명령 찾기").text_lg()
                    .font_weight(FontWeight::SEMIBOLD).child("명령 찾기"))
                .child(label("command-shortcut", shortcut).text_color(rgb(colors.ink))))
            .child(div().px_4().flex_none().child(self.query.clone()))
            .child(div().w_full().px_4().min_h_0().flex_1().flex().flex_col()
                .child(div().id("command-columns").accessibility_id("command-columns").role(Role::Group)
                    .aria_label("명령, 영역, 상태").bg(rgb(colors.bar)).px_3().py_2().flex_none()
                    .child(columns("명령", "영역", "상태")))
                .child(div().id("command-rows").accessibility_id("command-rows").role(Role::List)
                    .aria_label(format!("문맥별 명령 · {count}건")).w_full().min_h_0().flex_1().flex().flex_col()
                    .overflow_y_scroll().track_scroll(&self.rows).children(rows)
                    .when(count == 0, |list| list.child(div().px_3().py_2().child("명령 이름이나 영역을 바꿔 검색하십시오.")))))
            .child(div().w_full().flex().flex_col().gap_1().px_4().flex_none()
                .child(div().id("command-selection").accessibility_id("command-selection").role(Role::Status)
                    .aria_label(status.clone()).font_weight(FontWeight::SEMIBOLD).child(status))
                .child(label("command-context", context).text_color(rgb(colors.ink)).truncate()))
            .child(self.footer(runnable, colors, cx));
        div().w_full().min_h_0().flex_1().flex().items_center().justify_center()
            .bg(rgb(system.map_or(0xe3e9f1, |s| s.background))).child(dialog)
    }
}
