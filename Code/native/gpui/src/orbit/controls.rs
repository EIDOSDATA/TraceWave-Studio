//! @brief 3D 전용 단추와 키보드 탐색, 화면의 실제 초점 위치를 함께 관리한다.

use super::*;
use crate::workspace::FocusTarget;
use gpui::{AccessibleAction, Div, KeyDownEvent, Stateful};
use camera::Action;

/// @brief 늦게 열린 보기와 작업 결과에서 직접 연 보기에 같은 초점 순서를 사용한다.
pub(super) struct Controls
{
    pub(super) actions: [FocusTarget; 10],
    pub(super) image: FocusTarget,
    pub(super) layers: Vec<FocusTarget>,
    pub(super) body: [FocusTarget; 3],
    pub(super) details: FocusTarget,
    pub(super) layout: FocusTarget,
    pub(super) origin: Option<(gpui::FocusHandle, Option<usize>)>,
    pub(super) max_height: std::cell::Cell<Option<Pixels>>,
}

impl Controls
{
    pub(super) fn new(count: usize, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            actions: std::array::from_fn(|i| FocusTarget::new(32 + i as isize, window, cx)),
            image: FocusTarget::new(75, window, cx),
            layers: (0..count).map(|i| FocusTarget::new(42 + i as isize, window, cx)).collect(),
            body: std::array::from_fn(|i| FocusTarget::new(76 + i as isize, window, cx)),
            details: FocusTarget::new(79, window, cx),
            layout: FocusTarget::new(31, window, cx),
            origin: None,
            max_height: Default::default(),
        }
    }
}

/// @brief 한글 명령과 키 이름을 묶어서 줄을 바꾸고 보조 기술에는 같은 순서의 전체 안내를 제공한다.
pub(super) fn key_guide() -> Stateful<Div>
{
    let hints = [
        "휠로 포인터 위치 확대·축소", "가운데 단추로 화면 이동", "방향키 회전", "PageUp 확대", "PageDown 축소",
        "Enter 다음 몸체", "Home 전체 보기", "End 선택 맞춤",
    ];
    div().id("cad-keys").accessibility_id("cad-keys").role(Role::Label).aria_value(hints.join(" · "))
        .text_sm().text_color(rgb(0x425970)).flex().flex_wrap().gap_x_3()
        .children(hints.into_iter().map(|text| div().flex_none().max_w_full().child(text)))
}

/// @brief 접근성 실행 명령과 단추 클릭을 같은 동작으로 연결한다.
pub(super) fn action(
    element: Stateful<Div>, cx: &mut Context<Workspace>,
    apply: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> Stateful<Div>
{
    let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx| apply(workspace, window, cx)));
    let click = activate.clone();
    element.on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
}

impl OrbitView
{
    /// @brief 레이어와 몸체 단추는 별도로 유지하고 시야 변경은 도면 위에 한데 모은다.
    pub(super) fn toolbar(&self, targets: &Controls, cx: &mut Context<Workspace>) -> Div
    {
        let camera = |index: usize, id: &'static str, title: &'static str, command, cx: &mut Context<Workspace>|
        {
            let key = ["", "Home", "End", "", "←", "→", "↑", "↓", "PageUp", "PageDown"][index];
            let mut help = format!("3D 그림에 초점이 있을 때 {key} 키로 실행합니다.");
            if matches!(command, Action::Scale(_))
            {
                help.push_str(" 휠을 돌리면 포인터 위치를 기준으로 25%부터 1600%까지 조절합니다.");
            }
            let button = crate::tool_icons::hint(control(id, title, 32 + index as isize).px_1(), title, &help, None);
            targets.actions[index].track(action(button, cx,
                move |workspace, _, cx|
                {
                    if let Some(view) = &mut workspace.orbit
                    {
                        view.move_camera(command);
                        cx.notify();
                    }
                }))
        };
        let check = crate::tool_icons::hint(control("cad-refresh", "3D 갱신", 32), "3D 갱신",
            "최근 완료한 CAD의 원본과 대조합니다. 새로 계산하거나 다른 실행으로 바꾸지 않습니다.", None);
        let reload = action(check, cx, Workspace::refresh_cad_mesh);
        let toggle = action(control("cad-section-toggle", "단면", 35)
            .when(self.section.is_some(), |button| button.aria_label("단면 · 선택됨")
                .text_color(rgb(0xffffff)).bg(rgb(0x1464ce))), cx, Workspace::toggle_cad_section);
        div().w_full().min_w_0().flex().flex_wrap().items_center().gap_1()
            .when(self.section.is_none(), |bar| bar.child(self.focus_button(targets, cx)))
            .child(targets.actions[0].track(reload))
            .child(camera(1, "cad-fit", "전체 보기", Action::Fit, cx))
            .when(self.chosen.is_some(), |bar| bar.child(camera(2, "cad-fit-selection", "선택 맞춤", Action::Selection, cx)))
            .child(targets.actions[3].track(toggle))
            .child(camera(4, "cad-left", "왼쪽 회전", Action::Turn(-0.3), cx))
            .child(camera(5, "cad-right", "오른쪽 회전", Action::Turn(0.3), cx))
            .child(camera(6, "cad-tilt", "위로 회전", Action::Tilt(0.18), cx))
            .child(camera(7, "cad-down", "아래 회전", Action::Tilt(-0.18), cx))
            .child(camera(8, "cad-enlarge", "확대", Action::Scale(1.25), cx))
            .child(camera(9, "cad-reduce", "축소", Action::Scale(0.8), cx))
    }
}

impl Workspace
{
    /// @brief 그림에 초점이 있는 동안에만 방향·확대·몸체 순회 명령을 받아들인다.
    pub(super) fn cad_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>)
    {
        let key = &event.keystroke;
        if key.modifiers.control || key.modifiers.alt || key.modifiers.platform
        {
            return;
        }
        let action = match key.key.as_str()
        {
            "left" => Action::Turn(-0.3),
            "right" => Action::Turn(0.3),
            "up" => Action::Tilt(0.18),
            "down" => Action::Tilt(-0.18),
            "pageup" => Action::Scale(1.25),
            "pagedown" => Action::Scale(0.8),
            "home" => Action::Fit,
            "end" => Action::Selection,
            "enter" =>
            {
                self.step_cad_body(key.modifiers.shift, cx);
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        if let Some(view) = &mut self.orbit
        {
            view.move_camera(action);
            cx.stop_propagation();
            cx.notify();
        }
    }
}
