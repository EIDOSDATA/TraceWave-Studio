//! @brief 도구 막대의 표시 순서를 키보드 탐색과 편집 복귀에 함께 사용한다.

use super::{Action, Tool, Workspace};
use crate::workspace::focus_reveal::FocusTarget;
use gpui::{Context, Div, FocusHandle, KeyDownEvent, Stateful, Window, prelude::*};

/// @brief 상태를 읽는 스냅 설명과 배율은 명령 사이의 탭 정지점에 넣지 않는다.
const ORDER: [Action; 9] = [
    Action::Select, Action::Create(Tool::Line), Action::Create(Tool::Arc), Action::Coordinates,
    Action::Fit, Action::Snap, Action::Unit, Action::Smaller, Action::Larger,
];

/// @brief 도구를 숨기거나 막대가 두 줄로 바뀌어도 각 단추에 같은 초점을 유지한다.
pub(in crate::workspace) struct Toolbar
{
    targets: [FocusTarget; ORDER.len()],
}

/// @brief 키를 누른 시점에 보이는 명령만 이동 후보에 넣고 일반 탭과 조합 키는 창에 맡긴다.
fn destination(current: Action, key: &str, modified: bool, visible: impl Fn(Action) -> bool) -> Option<Action>
{
    if modified || !matches!(key, "left" | "right" | "home" | "end") || !visible(current)
    {
        return None;
    }
    let index = ORDER.iter().position(|action| *action == current)?;
    let mut commands = ORDER.into_iter().filter(|action| visible(*action));
    match key
    {
        "home" => commands.next(),
        "end" => commands.next_back(),
        "right" => ORDER[index + 1..].iter().chain(&ORDER[..=index]).copied().find(|item| visible(*item)),
        "left" => ORDER[index..].iter().chain(&ORDER[..index]).rev().copied().find(|item| visible(*item)),
        _ => None,
    }
}

impl Toolbar
{
    /// @brief 도구 막대 안에서의 탭 순서는 다른 패널의 번호에 의존하지 않는다.
    pub(in crate::workspace) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            targets: std::array::from_fn(|index| FocusTarget::new(index as isize + 1, window, cx)),
        }
    }

    /// @brief 단추와 복귀 명령은 항상 같은 대상에 연결한다.
    fn target(&self, action: Action) -> &FocusTarget
    {
        let index = ORDER.iter().position(|item| *item == action).expect("기판 도구 순서가 필요합니다.");
        &self.targets[index]
    }

    /// @brief 초점을 받은 도구가 하단 작업 표시줄에 가리지 않도록 위치를 복원한다.
    pub(super) fn track(&self, action: Action, button: Stateful<Div>) -> Div
    {
        self.target(action).track(button).flex_none()
    }

    /// @brief 도면 집중을 시작한 키보드 위치가 막대 안에 있는 경우에만 복귀 대상으로 취급한다.
    pub(in crate::workspace) fn focused(&self, window: &Window) -> Option<FocusHandle>
    {
        self.targets.iter().map(FocusTarget::handle).find(|handle| handle.is_focused(window))
    }

    /// @brief 도형 편집을 종료한 뒤 원래 누른 선 또는 원호 단추로 복귀한다.
    pub(in crate::workspace) fn creation(&self, tool: Tool) -> FocusHandle
    {
        self.target(Action::Create(tool)).handle()
    }

    /// @brief 속성 편집의 일반 진입점과 좌표 입력 도구의 진입점을 구분한다.
    pub(super) fn coordinates(&self) -> FocusHandle
    {
        self.target(Action::Coordinates).handle()
    }
}

impl Workspace
{
    /// @brief 도구 막대 내부의 방향키만 처리해 도면과 수치 입력의 키를 가로채지 않는다.
    pub(super) fn toolbar_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(toolbar) = &self.drawing_tool_focus else
        {
            return;
        };
        let Some(index) = toolbar.targets.iter().position(|target| target.handle().is_focused(window)) else
        {
            return;
        };
        let stroke = &event.keystroke;
        if let Some(action) = destination(ORDER[index], &stroke.key, stroke.modifiers.modified(),
            |action| self.can_use_tool(action))
        {
            cx.stop_propagation();
            toolbar.target(action).focus_after_layout(&self.scroll, window, cx);
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests;
