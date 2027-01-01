//! @brief 명령 검색과 선택 상태를 가운데에 두고 목록만 독립적으로 스크롤한다.

use super::{Command, Item, Palette, Studio, actions::Action};
use crate::preferences::{self, ShortcutCommand};
use crate::workspace::label;
use gpui::{Context, Div, FontWeight, Role, Stateful, div, prelude::*, px, relative, rgb};

/// @brief 같은 행에서 제목과 영역, 차단 사유를 읽을 수 있도록 열 폭을 일치시킨다.
fn columns(command: &str, area: &str, state: &str, shortcut: Option<String>) -> Div
{
    div().w_full().flex().items_start().gap_2().text_sm()
        .child(div().w(relative(0.35)).min_w_0().flex().items_start().justify_between().gap_1()
            .child(command.to_owned())
            .when_some(shortcut, |cell, key| cell.child(div().flex_none().pr_2().child(key))))
        .child(div().w(relative(0.17)).min_w_0().child(area.to_owned()))
        .child(div().flex_1().min_w_0().flex().flex_wrap().gap_x_1()
            .children(state.split_whitespace().map(|word| div().flex_none().max_w_full().child(word.to_owned()))))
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

/// @brief 선택 이름과 개정이 한 줄에 들어가지 않으면 개정을 다음 줄에 두고 보조 기술에는 원문을 유지한다.
fn command_context(studio: &Studio, colors: Colors, cx: &Context<Studio>) -> Stateful<Div>
{
    if let Some(workspace) = &studio.workspace
    {
        let (name, revision) = workspace.read(cx).command_context();
        let full = format!("{name} · {revision}");
        div().id("command-context").accessibility_id("command-context")
            .role(Role::Label).aria_label(full.clone()).aria_value(full).text_sm().text_color(rgb(colors.ink))
            .w_full().flex().flex_wrap().items_center().justify_between().gap_x_2()
            .child(div().flex_none().max_w_full().truncate().child(name))
            .child(div().flex_none().max_w_full().child(revision))
    }
    else
    {
        label("command-context", "시작 화면 · 프로젝트 없음".to_owned()).text_color(rgb(colors.ink))
    }
}

impl Palette
{
    /// @brief 클릭은 선택, 두 번 클릭과 Enter 및 접근성 실행은 검사를 통과한 명령만 실행한다.
    fn row(&self, item: &'static Item, action: &str, order: usize, selected: bool,
        colors: Colors, cx: &mut Context<Studio>) -> Stateful<Div>
    {
        let command = item.command;
        let key = (command == Command::Rename).then(||
        {
            ShortcutCommand::Rename.shortcut(preferences::current(cx).shortcuts)
        });
        let mut title = format!("{} · {} · {action}", item.title, item.area);
        if let Some(shortcut) = &key
        {
            title.push_str(&format!(" · 단축키 {shortcut}"));
        }
        if selected
        {
            title.push_str(" · 선택됨");
        }
        let button = self.button(item.id, title, 10 + order as isize)
            .track_focus(&self.row_focus[order])
            .w_full().flex_none().rounded_none().border_1().border_color(rgb(colors.border)).px_3().py_1()
            .when(selected, |row| row.border_l_4().border_color(rgb(colors.accent))
                .bg(rgb(colors.choice)).text_color(rgb(colors.choice_ink)))
            .focus(move |style| style.border_color(rgb(colors.accent)).underline())
            .hover(move |style| style.border_color(rgb(colors.accent)))
            .child(columns(item.title, item.area, action, key));
        self.bind(button, Action::Row(command), cx)
    }

    /// @brief 실행할 수 없는 이유는 선택 행 아래에 두고 실행 단추에도 상태를 표시한다.
    fn footer(&self, runnable: bool, colors: Colors, cx: &mut Context<Studio>) -> Div
    {
        let close = self.button("command-close", "닫기", 31).child("닫기")
            .border_2().border_color(rgb(colors.border)).px_4().py_2()
            .focus(move |style| style.border_color(rgb(colors.accent)).underline())
            .hover(move |style| style.border_color(rgb(colors.accent)));
        let run = self.button("command-run", "선택 명령 실행", 32)
            .min_w(gpui::rems(9.5)).flex().items_center().justify_center()
            .border_2().border_color(rgb(colors.border)).px_4().py_2();
        let run = if runnable
        {
            let enabled = run.child("선택 명령 실행").bg(rgb(colors.accent)).text_color(rgb(colors.accent_ink))
                .border_color(rgb(colors.accent))
                .focus(move |style| style.border_color(rgb(colors.ink)).underline())
                .hover(|style| style.underline());
            self.bind(enabled, Action::Run, cx)
        }
        else
        {
            run.tab_stop(false).cursor_default().child("실행 불가")
                .aria_label("선택 명령 실행 · 사용 불가").bg(rgb(colors.bar))
        };
        let actions = div().flex().gap_2()
            .child(self.bind(close, Action::Close, cx))
            .child(run);
        div().w_full().flex().flex_wrap().items_center().justify_between().gap_2().flex_none()
            .border_t_1().border_color(rgb(colors.border)).px_4().py_2()
            .child(label("command-keys", "↑ ↓ 선택 · Enter 실행 · Esc 닫기".to_owned())
                .aria_label("위아래 방향키 선택 · Enter 실행 · Esc 닫기").text_color(rgb(colors.ink)))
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
        let origin = studio.workspace.as_ref().and_then(|workspace|
        {
            workspace.read(cx).command_origin(&self.return_focus, cx)
        });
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
        let dialog = div().id("command-dialog").accessibility_id("command-dialog")
            .role(Role::Dialog).aria_label("명령 찾기").size_full().min_h_0().min_w_0()
            .max_w(px(980.)).max_h(px(650.)).flex().flex_col().gap(px(6.))
            .bg(rgb(colors.paper)).text_color(rgb(colors.ink)).border_1().border_color(rgb(colors.border))
            .on_key_down(cx.listener(Studio::palette_key))
            .child(div().w_full().flex().flex_wrap().justify_between().items_center().gap_2().flex_none().px_4().py_2()
                .bg(rgb(colors.bar)).border_b_1().border_color(rgb(colors.border))
                .child(div().id("command-title").accessibility_id("command-title")
                    .role(Role::Heading).aria_level(1).aria_label("명령 찾기").text_lg()
                    .font_weight(FontWeight::SEMIBOLD).child("명령 찾기"))
                .when_some(origin, |header, field|
                {
                    header.child(label("command-origin", format!("복귀 위치 · {field}"))
                        .text_sm().text_color(rgb(colors.ink)))
                })
                .child(div().flex().items_center().gap_4()
                    .child(label("command-count", format!("검색 결과 {count}건")).text_color(rgb(colors.ink)))
                    .child(label("command-shortcut", shortcut).text_color(rgb(colors.ink)))))
            .child(div().px_4().flex_none().child(self.query.clone()))
            .child(div().w_full().px_4().min_h_0().flex_1().flex().flex_col()
                .child(div().id("command-columns").accessibility_id("command-columns").role(Role::Group)
                    .aria_label("명령, 영역, 상태").bg(rgb(colors.bar)).px_3().py_2().flex_none()
                    .child(columns("명령", "영역", "상태", None)))
                .child(div().id("command-rows").accessibility_id("command-rows").role(Role::List)
                    .aria_label(format!("문맥별 명령 · {count}건")).w_full().min_h_0().flex_1().flex().flex_col()
                    .overflow_y_scroll().track_scroll(&self.rows).children(rows)
                    .when(count == 0, |list| list.child(div().px_3().py_2().child("명령 이름이나 영역을 바꿔 검색하십시오.")))))
            .child(div().w_full().flex().flex_col().gap_1().px_4().flex_none()
                .child(div().id("command-selection").accessibility_id("command-selection").role(Role::Status)
                    .aria_label(status.clone()).font_weight(FontWeight::SEMIBOLD).child(status))
                .child(command_context(studio, colors, cx)))
            .child(self.footer(runnable, colors, cx));
        div().w_full().min_h_0().flex_1().flex().items_center().justify_center()
            .px(px(16.)).pt(px(8.)).pb(px(10.)).bg(rgb(system.map_or(0xe3e9f1, |s| s.background))).child(dialog)
    }
}
