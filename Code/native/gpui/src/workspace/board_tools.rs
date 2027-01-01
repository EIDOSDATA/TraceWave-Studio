//! @brief 기판 위에 현재 편집 도구, 점 입력, 화면 배율과 길이 단위를 한 줄부터 배치한다.

use super::{Pane, Tool, Workspace, control_frame_base, label, layer_control};
use crate::tool_icons::{hint, icon};
use gpui::{AccessibleAction, Context, Div, FontWeight, Role, Stateful, div, prelude::*, px, rgb};

mod command;
pub(super) mod feedback;
mod hints;
mod keyboard;

pub(super) use keyboard::Toolbar;

use command::Action;

const BLUE: u32 = 0x1464ce;
const INK: u32 = 0x20344c;
const LINE: u32 = 0x647b92;

/// @brief 속성 편집과 도면 집중 단추에 초점을 되돌리면 밑줄과 짙은 테두리를 함께 표시한다.
pub(super) fn panel_command(id: &'static str, name: &'static str, order: isize) -> Stateful<Div>
{
    super::named_control_frame(id, name, order).border_color(rgb(LINE))
        .focus(|style| style.border_color(rgb(0x0b2545)).bg(rgb(0xdceaf8)).underline())
}

/// @brief 포인터와 접근성 실행이 편집 상태와 현재 선택을 똑같이 검사하도록 연결한다.
fn bind(button: Stateful<Div>, action: Action, cx: &mut Context<Workspace>) -> Stateful<Div>
{
    let invoke = cx.listener(move |view, _: &(), window, cx| view.apply_tool(action, window, cx));
    button.focus(|style| style.underline().border_color(rgb(BLUE)).bg(rgb(0xdceaf8)).text_color(rgb(INK)))
        .on_click(cx.listener(move |view, _, window, cx| view.apply_tool(action, window, cx)))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| invoke(&(), window, cx))
}

/// @brief 표시 문구를 짧게 유지하되 접근성 이름에 실제 동작을 알린다.
fn button(
    id: &'static str, title: &str, name: &str, order: isize, action: Action, cx: &mut Context<Workspace>,
) -> Stateful<Div>
{
    let (symbol, usage) = hints::guide(action);
    let button = control_frame_base(id, name.to_owned(), order)
        .flex().items_center().flex_none().whitespace_nowrap().gap(px(4.)).px(px(5.))
        .child(icon(symbol, cx)).child(title.to_owned())
        .rounded(px(3.)).border_1().border_color(rgb(LINE)).bg(rgb(0xffffff)).text_color(rgb(INK))
        .hover(|style| style.border_color(rgb(BLUE)).underline());
    bind(hint(button, name, usage, None), action, cx)
}

impl Workspace
{
    /// @brief 도면에 초점이 있을 때 누른 Home도 전체 보기 단추와 같은 명령을 실행한다.
    pub(super) fn fit_board(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>)
    {
        self.apply_tool(Action::Fit, window, cx);
    }

    /// @brief 작은 창의 탐색 패널에서도 선택 순서와 취소 조건을 공유한다.
    pub(super) fn select_next_shape(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div>
    {
        button(id, "다음 도형", "다음 도형", 2, Action::Select, cx)
    }

    /// @brief 단추가 여러 줄로 배치돼도 표시 순서와 탭 순서를 연결한다.
    fn track_tool(&self, action: Action, button: Stateful<Div>) -> Div
    {
        self.drawing_tool_focus.as_ref().expect("기판 도구의 초점이 필요합니다.").track(action, button)
    }

    /// @brief 같은 초안에서 입력한 값은 도구 변경 단추를 숨겨 보존한다.
    fn editing_tools(&self, cx: &mut Context<Self>) -> Div
    {
        let mut group = div().flex().items_center().flex_wrap().gap_1().min_w_0();
        if self.can_use_tool(Action::Select)
        {
            let select = button("select-conductor", "선택", "다음 도형 선택", 2, Action::Select, cx)
                .bg(rgb(BLUE)).border_color(rgb(BLUE)).text_color(rgb(0xffffff));
            group = group.child(self.track_tool(Action::Select, select));
        }
        if self.can_use_tool(Action::Create(Tool::Line))
        {
            for (id, title, tool) in [
                ("board-create-line", "선", Tool::Line),
                ("board-create-arc", "원호", Tool::Arc),
            ]
            {
                let action = Action::Create(tool);
                group = group.child(self.track_tool(action, button(id, title, tool.title(), 2, action, cx)));
            }
        }
        if let Some(draft) = &self.geometry_draft
        {
            let name = draft.active_tool().title();
            group = group.child(label("board-tool-active", name.to_owned())
                .px_2().py_1().rounded(px(3.)).bg(rgb(BLUE)).text_color(rgb(0xffffff)));
        }
        if self.can_use_tool(Action::Coordinates)
        {
            let name = if self.geometry_draft.is_some()
            {
                "좌표 입력 · 다음 점 X"
            }
            else
            {
                "좌표 입력 · 선택 도체 속성"
            };
            let input = button("board-input-coordinates", "좌표 입력", name, 2, Action::Coordinates, cx);
            group = group.child(self.track_tool(Action::Coordinates, input));
        }
        else if self.can_use_tool(Action::Create(Tool::Line))
        {
            group = group.child(label("board-input-hint", "좌표 입력".to_owned())
                .aria_label("선·원호를 선택하거나 새 점을 만들 때 좌표 입력 가능")
                .text_size(px(13.)).text_color(rgb(0x5a6d83)).px_2().py_1());
        }
        group
    }

    /// @brief 확대와 전체 보기, 스냅 대상과 현재 표시 단위를 도면 바로 위에서 읽는다.
    pub(super) fn drawing_tools(&self, cx: &mut Context<Self>) -> Stateful<Div>
    {
        let (symbol, spoken_unit) = crate::core_display::unit_caption(self.length_unit);
        let scale = format!("{:.1}%", self.viewport.zoom() * 100.0).replace(".0%", "%");
        let mut toolbar = div().id("board-drawing-tools").accessibility_id("board-drawing-tools")
            .role(Role::Toolbar).aria_label("2D 도구 · 좌우 방향키로 이동 · Enter로 실행")
            .tab_group().tab_index(2).tab_stop(false)
            .on_key_down(cx.listener(Self::toolbar_key)).min_w_0().w_full().flex().flex_wrap().items_center()
            .text_size(px(13.)).line_height(px(18.)).gap_2().p_1().border_1().border_color(rgb(0xd5deea))
            .bg(rgb(0xf5f8fc)).text_color(rgb(INK)).child(self.editing_tools(cx))
            .child(self.track_tool(Action::Fit, button("board-fit", "전체 보기", "전체 보기", 2, Action::Fit, cx)));
        if self.can_use_tool(Action::Snap)
        {
            let enabled = self.board_edit.snapping;
            let state = if enabled
            {
                "끝점·중심·교차·격자"
            }
            else
            {
                "자유 위치"
            };
            let (symbol, usage) = hints::guide(Action::Snap);
            let name = "끝점·원호 중심·선분 교차점·격자 스냅";
            let toggle = layer_control("board-snap".into(), "스냅", enabled, 2)
                .aria_label(name).border_color(rgb(LINE)).bg(rgb(0xffffff))
                .gap(px(4.)).px(px(5.)).whitespace_nowrap().child(icon(symbol, cx));
            toolbar = toolbar.child(div().flex().items_center().gap_1()
                .child(self.track_tool(Action::Snap, bind(hint(toggle, name, usage, None), Action::Snap, cx)))
                // @brief 스냅을 끌 때 도구 모음이 한 줄로 줄어 포인터 아래 도면이 밀리지 않게 한다.
                .child(label("board-snap-mode", state.to_owned()).text_size(px(12.)).min_w(px(124.)).whitespace_nowrap()));
        }
        let mut view = div().ml_auto().flex().items_center().flex_wrap().gap_1();
        if self.can_use_tool(Action::Unit)
        {
            let title = format!("단위 {symbol}");
            let name = format!("현재 창 단위 {symbol} · {spoken_unit} · 다음 표시 단위로 변경");
            view = view.child(self.track_tool(Action::Unit, button("board-unit", &title, &name, 2, Action::Unit, cx)));
        }
        else
        {
            view = view.child(label("board-unit-readonly", format!("단위 {symbol}")).px_2());
        }
        let smaller = button("board-zoom-out", "축소", "축소", 2, Action::Smaller, cx);
        let larger = button("board-zoom-in", "확대", "확대", 2, Action::Larger, cx);
        toolbar.child(view.child(self.track_tool(Action::Smaller, smaller))
            .child(label("board-zoom-value", scale).min_w(px(48.)).text_center()
                .text_color(rgb(INK)).font_weight(FontWeight::SEMIBOLD))
            .child(self.track_tool(Action::Larger, larger)))
    }
}
