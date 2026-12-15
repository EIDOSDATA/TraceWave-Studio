//! @brief 정투영 그림의 좌표계와 클릭 선택에 같은 프레임을 사용한다.

use super::*;
use controls::Controls;
use gpui::{Div, MouseButton};

impl OrbitView
{
    /// @brief 모양이 긴 기판도 중심을 유지해 시야에 맞추고 포인터와 키보드의 선택을 일치시킨다.
    pub(super) fn projection(
        &self, targets: &Controls, visible: usize, height: Pixels, cx: &mut Context<Workspace>,
    ) -> Div
    {
        let create = self.frame.clone();
        let draw = self.frame.clone();
        let layout_mesh = self.mesh.clone();
        let paint_mesh = self.mesh.clone();
        let hidden = self.hidden_layers.clone();
        let section = self.section.as_ref().and_then(SectionView::plane);
        let guide = self.section.as_ref().and_then(SectionView::guide);
        let model = self.envelope;
        let camera = self.camera;
        let envelope = self.envelope_in_view();
        let chosen = self.chosen;
        let image = div().id("cad-view").accessibility_id("cad-view").role(Role::Image)
            .aria_label(format!("CAD 표시 메시 · 몸체 {}개 중 {visible}개 표시 · 휠로 포인터 위치 확대·축소 · 가운데 단추로 화면 이동", self.mesh.bodies.len()))
            .w_full().h(height).overflow_hidden().border_2().border_color(rgb(0xd5deea)).bg(rgb(0xf4f7fb))
            .focus(|style| style.border_color(rgb(0x1464ce)))
            .when(self.pan.is_some(), |image| image.cursor(gpui::CursorStyle::ClosedHand))
            .on_scroll(cx.listener(Workspace::zoom_cad_at_pointer))
            .on_mouse_down(MouseButton::Middle, cx.listener(Workspace::press_cad_button))
            .on_mouse_down(MouseButton::Left, cx.listener(Workspace::press_cad_button))
            .on_mouse_down_out(cx.listener(Workspace::press_outside_cad))
            .on_mouse_move(cx.listener(Workspace::move_cad_pan))
            .on_mouse_up(MouseButton::Middle, cx.listener(Workspace::release_cad_button))
            .on_mouse_up(MouseButton::Left, cx.listener(Workspace::release_cad_button))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(Workspace::release_outside_cad))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Workspace::release_outside_cad))
            .on_hover(cx.listener(|view, inside, _, cx|
            {
                if !inside
                {
                    view.stop_cad_pan(cx);
                }
            }))
            .on_key_down(cx.listener(Workspace::cad_key))
            .on_click(cx.listener(|workspace, event: &ClickEvent, window, cx|
            {
                if let (Some(orbit), ClickEvent::Mouse(event)) = (&mut workspace.orbit, event)
                    && event.up.button == MouseButton::Left && orbit.buttons.accepts_click() && window.is_window_active()
                {
                    let body = orbit.frame.borrow().as_ref().and_then(|frame| frame.surface.hit(event.up.position));
                    orbit.select(body);
                    if let Some(targets) = &orbit.controls
                    {
                        targets.image.handle().focus(window, cx);
                    }
                    cx.notify();
                }
            }))
            .child(canvas(move |bounds, window, _|
            {
                let mut frame = create.borrow_mut();
                let scale = window.scale_factor();
                if !frame.as_ref().is_some_and(|frame| frame.bounds == bounds
                    && frame.camera == camera && frame.surface.scale == scale)
                {
                    let view = camera.fit(envelope, bounds);
                    *frame = Some(project(&layout_mesh, bounds, view, camera, &hidden, section, scale));
                }
            }, move |_, _, window, _|
            {
                if let Some(frame) = draw.borrow().as_ref()
                {
                    paint(window, &paint_mesh, frame, chosen);
                    if let Some(guide) = guide
                    {
                        guide.paint_guide(model, envelope, camera, frame, window);
                    }
                }
            }).size_full());
        targets.image.track(image)
    }
}
