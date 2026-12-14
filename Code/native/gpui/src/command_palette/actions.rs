//! @brief 창을 그린 뒤 도착한 포인터·키보드·접근성 동작을 당시 선택과 대조한다.

use super::{Command, Palette, Studio};
use crate::workspace::control_frame_base;
use gpui::{AccessibleAction, ClickEvent, Context, Div, KeyboardButton, MouseButton, Stateful, Window, prelude::*};
use uuid::Uuid;

/// @brief 행의 선택과 실행, 하단의 실행과 닫기를 같은 유효 범위에서 처리한다.
#[derive(Clone, Copy)]
pub(super) enum Action
{
    Row(Command),
    Run,
    Close,
}

/// @brief 행은 포인터로 두 번 누르거나 키보드 Enter 또는 접근성 실행으로 연다.
pub(super) enum Activation
{
    Focus,
    Mouse(usize),
    Execute,
}

impl Palette
{
    /// @brief 공개 자동화 ID와 탭 순서는 유지하고 GPUI 내부 식별자만 교체한다.
    pub(super) fn button(&self, id: &'static str, name: impl Into<gpui::SharedString>, tab: isize) -> Stateful<Div>
    {
        let key = format!("{id}-{}", self.selection.generation());
        control_frame_base(key, name, tab).accessibility_id(id)
    }

    /// @brief 마우스를 뗄 때 선택을 바꿔 누른 뒤 검색 결과가 달라지면 클릭이 새 행으로 넘어가지 않게 한다.
    pub(super) fn bind(&self, button: Stateful<Div>, action: Action, cx: &mut Context<Studio>) -> Stateful<Div>
    {
        let generation = self.selection.generation();
        let invoke = cx.listener(move |studio, _: &(), window, cx|
        {
            studio.palette_action(generation, action, Activation::Execute, window, cx);
        });
        button
            .when(matches!(action, Action::Row(_)), |row|
            {
                row.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            })
            .on_click(cx.listener(move |studio, event: &ClickEvent, window, cx|
            {
                let activation = match event
                {
                    ClickEvent::Keyboard(event) if event.button == KeyboardButton::Enter => Activation::Execute,
                    ClickEvent::Mouse(event) => Activation::Mouse(event.up.click_count),
                    _ => Activation::Focus,
                };
                studio.palette_action(generation, action, activation, window, cx);
            }))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| invoke(&(), window, cx))
    }
}

impl Studio
{
    /// @brief 닫은 창이나 변경 전 결과에서 온 동작은 현재 선택·편집·초점을 그대로 둔다.
    fn palette_action(&mut self, generation: Uuid, action: Action, activation: Activation,
        window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(palette) = &self.command_palette else
        {
            return;
        };
        if palette.selection.generation() != generation
            || !palette.selection.current_shortcuts(crate::preferences::shortcut_generation(cx))
            || palette.query.read(cx).committed_value().is_none()
        {
            return;
        }
        match action
        {
            Action::Row(command) => self.activate_row(command, activation, window, cx),
            Action::Run => self.run_palette_command(window, cx),
            Action::Close => self.close_command_palette(window, cx),
        }
    }
}
