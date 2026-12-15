//! @brief 정투영 그림 안에서 포인터가 가리키는 지점을 유지하며 시야를 확대하거나 축소한다.

use super::{Camera, Envelope, Workspace, camera::Action};
use crate::viewport_zoom::wheel_steps;
use gpui::{Bounds, Context, Pixels, Point, ScrollEvent, ScrollSource, Window};

mod pan;
pub(super) use pan::Pan;

#[cfg(test)]
mod tests;

impl Camera
{
    /// @brief 실제 배율 제한을 적용한 뒤 포인터에서 시야 중심까지의 거리 변화를 메시 단위로 상쇄한다.
    fn zoom_at(&mut self, bounds: Bounds<Pixels>, envelope: Envelope, position: Point<Pixels>, steps: f64)
    {
        let view = self.fit(envelope, bounds);
        let before = self.scale(bounds, view);
        self.change(Action::Scale(1.25_f64.powf(steps)));
        let after = self.scale(bounds, view);
        if before == after
        {
            return;
        }
        let delta = after.recip() - before.recip();
        let center = bounds.center();
        self.offset[0] += f64::from(position.x - center.x) * delta;
        self.offset[1] += f64::from(position.y - center.y) * delta;
    }
}

impl Workspace
{
    /// @brief 세로 휠만 그림에서 소비한다. 다음 그리기까지 직전 경계를 재사용해 연속 입력을 모두 반영한다.
    pub(super) fn zoom_cad_at_pointer(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if event.source != ScrollSource::Pointer || !window.is_window_active()
        {
            return;
        }
        let Some(steps) = wheel_steps(event.delta) else
        {
            return;
        };
        let Some(orbit) = &mut self.orbit else
        {
            return;
        };
        let Some(bounds) = orbit.frame.borrow().as_ref().map(|frame| frame.bounds) else
        {
            return;
        };
        if !bounds.contains(&event.position) || bounds.size.width <= gpui::px(0.) || bounds.size.height <= gpui::px(0.)
        {
            return;
        }
        cx.stop_propagation();
        if orbit.pan.is_some()
        {
            return;
        }
        let camera = orbit.camera;
        orbit.camera.zoom_at(bounds, orbit.envelope_in_view(), event.position, steps);
        if camera != orbit.camera
        {
            cx.notify();
        }
    }
}
