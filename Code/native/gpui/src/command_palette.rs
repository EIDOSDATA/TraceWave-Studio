//! @brief 현재 창에서 실행할 수 있는 명령을 검색하고 기존 작업 진입점으로 연결한다.

use gpui::{Context, Div, Entity, FocusHandle, KeyDownEvent, Role, ScrollHandle, Subscription, Window, div, prelude::*, rgb};

use crate::note::Note;
use crate::workspace::{control, label, named_control_frame};
use crate::Studio;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Command
{
    Arc,
    Line,
    Endpoints,
    Rename,
    Properties,
    Stack,
    Surface,
    Scenario,
    Installation,
    Part,
    Design,
    Review,
    Results,
    Jobs,
    Preferences,
    Environment,
}

struct Item
{
    command: Command,
    id: &'static str,
    title: &'static str,
    area: &'static str,
    aliases: &'static str,
}

const ITEMS: [Item; 16] = [
    Item {command:Command::Arc, id:"command-arc", title:"원호 만들기", area:"설계 / 도형", aliases:"arc 곡선 생성"},
    Item {command:Command::Line, id:"command-line", title:"선 만들기", area:"설계 / 도형", aliases:"line 선분 직선 생성"},
    Item {command:Command::Endpoints, id:"command-endpoints", title:"선택 도형의 끝점 찾기", area:"설계 / 편집", aliases:"endpoint 선 원호 손잡이"},
    Item {command:Command::Rename, id:"command-rename", title:"선택 도체 이름 바꾸기", area:"설계 / 선택", aliases:"rename 원호 표시 이름 변경"},
    Item {command:Command::Properties, id:"command-properties", title:"선택 도형 속성 편집", area:"설계 / 속성", aliases:"properties 선폭 좌표"},
    Item
    {
        command: Command::Stack,
        id: "command-stack",
        title: "기본 적층",
        area: "설계 / 기판",
        aliases: "stack stackup 기판 단면 명목 두께",
    },
    Item
    {
        command: Command::Surface,
        id: "command-surface",
        title: "표면층과 개구",
        area: "설계 / 기판",
        aliases: "surface opening mask coverlay 표면층 개구 피복",
    },
    Item
    {
        command: Command::Scenario,
        id: "command-scenario",
        title: "활성 시나리오",
        area: "설계 / 기판",
        aliases: "scenario 활성 시나리오 전환",
    },
    Item
    {
        command: Command::Installation,
        id: "command-installation",
        title: "설치 조건",
        area: "설계 / 기판",
        aliases: "installation mounting 설치 조건 온도 습도 방향",
    },
    Item
    {
        command: Command::Part,
        id: "command-part",
        title: "외부 물체",
        area: "설계 / 기판",
        aliases: "part step 외부 물체 이동 회전",
    },
    Item {command:Command::Design, id:"command-design", title:"2D 설계 열기", area:"설계", aliases:"board 설계 기판"},
    Item {command:Command::Review, id:"command-review", title:"해석 실행 전 검토", area:"해석", aliases:"원호 solver 메시 자원 입력 검사"},
    Item {command:Command::Results, id:"command-results", title:"저장한 결과 보기", area:"결과", aliases:"results s11 과거"},
    Item {command:Command::Jobs, id:"command-jobs", title:"작업과 진행 상태 보기", area:"작업", aliases:"jobs 실행 취소 이력"},
    Item {command:Command::Preferences, id:"command-preferences", title:"화면과 키보드 환경설정", area:"환경설정", aliases:"preferences 글자 배율"},
    Item {command:Command::Environment, id:"command-environment", title:"작업자 연결 진단", area:"환경 / 진단", aliases:"environment occt openems csxcad"},
];

fn matches(query: &str, shortcuts: tracewave_core::DesktopShortcuts) -> Vec<&'static Item>
{
    let query = query.to_lowercase();
    let rename = crate::preferences::ShortcutCommand::Rename.shortcut(shortcuts).to_lowercase();
    ITEMS.iter().filter(|item| {
        query.split_whitespace().all(|term| item.title.to_lowercase().contains(term)
            || item.area.to_lowercase().contains(term) || item.aliases.contains(term)
            || item.command == Command::Rename && rename == term)
    }).collect()
}

pub(super) struct Palette
{
    query: Entity<Note>,
    previous_query: String,
    selected: Option<Command>,
    return_focus: FocusHandle,
    rows: ScrollHandle,
    _observe_query: Subscription,
}

impl Palette
{
    fn choices(&self, cx: &Context<Studio>) -> Vec<&'static Item>
    {
        matches(self.query.read(cx).value(), crate::preferences::current(cx).shortcuts)
    }

    fn selected_index(&self, choices: &[&Item]) -> usize
    {
        choices.iter().position(|item| Some(item.command) == self.selected).unwrap_or_default()
    }

    pub(super) fn render(&self, studio: &Studio, cx: &mut Context<Studio>) -> Div
    {
        let choices = self.choices(cx);
        let index = self.selected_index(&choices);
        let selected = choices.get(index);
        let (status, runnable) = selected.map_or_else(|| ("검색 결과 없음".to_owned(),false), |item| {
            let blocker = studio.command_blocker(item.command,cx);
            (format!("{} · {}",item.title,blocker.unwrap_or("실행 가능")),blocker.is_none())
        });
        let rows = choices.into_iter().enumerate().map(|(order,item)| {
            let action = studio.command_blocker(item.command,cx).unwrap_or("실행 가능");
            let command = item.command;
            named_control_frame(item.id,format!("{} · {} · {action}",item.title,item.area),10 + order as isize)
                .aria_selected(order == index)
                .when(order == index, |row| row.bg(rgb(0xdceaf8)).border_color(rgb(0x125ca5)))
                .child(columns(item.title,item.area,action))
                .on_click(cx.listener(move |studio, _, _, cx| {
                    if let Some(palette) = &mut studio.command_palette
                    {
                        palette.selected = Some(command);
                        cx.notify();
                    }
                }))
        }).collect::<Vec<_>>();
        div().w_full().min_h_0().flex_1().flex().flex_col().gap_3()
            .on_key_down(cx.listener(Studio::palette_key))
            .child(crate::heading("command-title","명령 찾기".into()))
            .child(self.query.clone())
            .child(columns("명령","영역","상태"))
            .child(div().id("command-rows").role(Role::List).aria_label("문맥별 명령").w_full().min_h_0()
                .flex_1().flex().flex_col().gap_1().overflow_y_scroll().track_scroll(&self.rows)
                .children(rows))
            .child(div().id("command-selection").accessibility_id("command-selection").role(Role::Status)
                .aria_label(status.clone()).child(status))
            .child(label("command-keys","↑ / ↓ 선택 · Enter 실행 · Esc 닫기".to_owned()))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("command-close","닫기",31).on_click(cx.listener(|studio, _, window, cx| studio.close_command_palette(window,cx))))
                .child(control("command-run","선택 명령 실행",32)
                    .when(!runnable, |button| button.text_color(rgb(0x627386)))
                    .on_click(cx.listener(|studio, _, window, cx| studio.run_palette_command(window,cx)))))
    }
}

impl Studio
{
    /// @brief 호출 위치를 저장하고 현재 문맥의 명령 입력에 초점을 둔다.
    pub(super) fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.command_palette.is_some()
        {
            return;
        }
        let return_focus = window.focused(cx).unwrap_or_else(|| self.command_button.clone());
        let query = cx.new(|cx| Note::new("command-query","찾을 명령",cx).with_tab_index(1));
        let _observe_query = cx.observe(&query, |studio, editor, cx| {
            let value = editor.read(cx).value();
            if let Some(palette) = &mut studio.command_palette && palette.previous_query != value
            {
                palette.previous_query = value.to_owned();
                palette.selected = None;
                palette.rows.set_offset(Default::default());
                cx.notify();
            }
        });
        query.read(cx).focus.clone().focus(window,cx);
        self.command_palette = Some(Palette {query, previous_query:String::new(), selected:None, return_focus,
            rows:ScrollHandle::new(), _observe_query});
        cx.notify();
    }

    pub(super) fn open_palette_from_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if crate::preferences::ShortcutCommand::Palette.matches(crate::preferences::current(cx).shortcuts, &event.keystroke)
        {
            cx.stop_propagation();
            self.open_command_palette(window,cx);
        }
    }

    fn palette_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(palette) = &mut self.command_palette else
        {
            return;
        };
        let query = palette.query.read(cx);
        if query.committed_value().is_none()
        {
            return;
        }
        match event.keystroke.key.as_str()
        {
            "escape" => self.close_command_palette(window,cx),
            "enter" if query.focus.is_focused(window) => self.run_palette_command(window,cx),
            "up" | "down" if query.focus.is_focused(window) =>
            {
                let choices = palette.choices(cx);
                let index = palette.selected_index(&choices);
                let next = if event.keystroke.key == "up" {index.saturating_sub(1)} else {index.saturating_add(1)};
                if let Some(item) = choices.get(next)
                {
                    palette.selected = Some(item.command);
                    palette.rows.scroll_to_item(next);
                    cx.notify();
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn close_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(palette) = self.command_palette.take()
        {
            palette.return_focus.focus(window,cx);
            cx.notify();
        }
    }

    fn command_blocker(&self, command: Command, cx: &Context<Self>) -> Option<&'static str>
    {
        match command
        {
            Command::Preferences | Command::Environment => None,
            _ => self.workspace.as_ref().map_or(Some("프로젝트를 먼저 여십시오."), |workspace| workspace.read(cx).command_blocker(command)),
        }
    }

    /// @brief 실행하는 순간에 선택과 프로젝트 문맥을 다시 확인한다.
    fn run_palette_command(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(palette) = &self.command_palette else
        {
            return;
        };
        if palette.query.read(cx).committed_value().is_none()
        {
            return;
        }
        let choices = palette.choices(cx);
        let Some(selected) = choices.get(palette.selected_index(&choices)).map(|item| item.command) else
        {
            return;
        };
        if self.command_blocker(selected,cx).is_some()
        {
            return;
        }
        self.close_command_palette(window,cx);
        match selected
        {
            Command::Preferences => self.show_preferences(cx),
            Command::Environment => self.show_environment(cx),
            _ =>
            {
                if let Some(workspace) = &self.workspace
                {
                    workspace.update(cx, |workspace, cx| workspace.execute_command(selected,window,cx));
                }
            }
        }
    }
}

fn columns(command: &str, area: &str, state: &str) -> Div
{
    div().w_full().flex().items_start().gap_2().text_sm()
        .child(div().w(gpui::relative(0.36)).min_w_0().child(command.to_owned()))
        .child(div().w(gpui::relative(0.20)).min_w_0().child(area.to_owned()))
        .child(div().flex_1().min_w_0().child(state.to_owned()))
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 표시 이름과 영역 및 검색어의 교차 검색을 확인한다.
    #[test]
    fn matches_hangul_and_aliases()
    {
        let keys = tracewave_core::DesktopShortcuts::default();
        let arc = matches("원호", keys);
        assert_eq!(arc.len(),4);
        assert!(matches("arc 설계", keys).iter().any(|row| row.command == Command::Arc));
        assert!(matches("stackup 두께", keys).iter().any(|row| row.command == Command::Stack));
        assert!(matches("OCCT 진단", keys).iter().any(|row| row.command == Command::Environment));
        assert!(matches("검수 일치 없음", keys).is_empty());
    }
}
