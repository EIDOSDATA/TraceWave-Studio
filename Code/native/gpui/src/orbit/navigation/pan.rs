//! @brief 3D 형상에서 가운데 단추를 끌어도 모델과 선택은 바꾸지 않고 정투영 시야만 옮긴다.

use super::{Bounds, Camera, Context, Envelope, Pixels, Point, Window, Workspace};
use crate::orbit::OrbitView;
use gpui::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent};

#[cfg(test)]
mod tests;

/// @brief 혼합 입력과 영역 변경을 구별하도록 누른 위치와 시작 시야를 한 번만 기록한다.
#[derive(Clone, Copy)]
pub(in crate::orbit) struct Pan
{
    bounds: Bounds<Pixels>,
    origin: Point<Pixels>,
    offset: [f64; 2],
    scale: f64,
}

impl Pan
{
    /// @brief 현재 회전각과 전체 또는 선택 맞춤을 적용한 화면 배율을 고정한다.
    fn begin(camera: Camera, envelope: Envelope, bounds: Bounds<Pixels>, origin: Point<Pixels>) -> Option<Self>
    {
        let scale = camera.scale(bounds, camera.fit(envelope, bounds));
        if !bounds.contains(&origin) || !scale.is_finite() || scale <= 0.
        {
            return None;
        }
        Some(Self { bounds, origin, offset: camera.offset, scale })
    }

    /// @brief 이동 횟수와 무관하게 처음부터 현재까지의 차이만 사용한다. 그림이 바뀌면 마지막 시야를 유지한다.
    fn offset_at(self, current: Option<Bounds<Pixels>>, position: Point<Pixels>) -> Option<[f64; 2]>
    {
        if current != Some(self.bounds) || !self.bounds.contains(&position)
        {
            return None;
        }
        Some([
            self.offset[0] + f64::from(position.x - self.origin.x) / self.scale,
            self.offset[1] + f64::from(position.y - self.origin.y) / self.scale,
        ])
    }
}

impl OrbitView
{
    /// @brief 창 전환과 작업 전환에서 늦은 놓기를 무시하되 직전 시야와 선택은 보존한다.
    pub(crate) fn reset_pointer(&mut self) -> bool
    {
        self.buttons = Default::default();
        self.pan.take().is_some()
    }

    /// @brief 실제로 그린 프레임의 내부 경계만 사용한다.
    fn drawing_bounds(&self) -> Option<Bounds<Pixels>>
    {
        self.frame.borrow().as_ref().map(|frame| frame.bounds)
    }

    /// @brief 이동과 놓기에서 같은 좌표 변환을 적용한다.
    fn follow_pointer(&mut self, position: Point<Pixels>)
    {
        if let Some(offset) = self.pan.and_then(|pan| pan.offset_at(self.drawing_bounds(), position))
        {
            self.camera.offset = offset;
        }
        else
        {
            self.pan = None;
        }
    }
}

impl Workspace
{
    /// @brief 단독 왼쪽 클릭이 끝날 때만 그림으로 초점을 옮긴다. 두 단추가 겹치면 진행 중인 이동을 중지한다.
    pub(in crate::orbit) fn press_cad_button(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(orbit) = &mut self.orbit else
        {
            return;
        };
        window.prevent_default();
        if !orbit.buttons.press(event.button) || !window.is_window_active()
        {
            orbit.buttons.cancel_click();
            self.stop_cad_pan(cx);
            cx.stop_propagation();
            return;
        }
        if event.button == MouseButton::Middle
        {
            orbit.pan = orbit.drawing_bounds().and_then(|bounds|
            {
                Pan::begin(orbit.camera, orbit.envelope_in_view(), bounds, event.position)
            });
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// @brief 한 단추를 그림 밖에서 누른 뒤 안에서 다른 단추를 눌러도 선택이나 이동을 시작하지 않는다.
    pub(in crate::orbit) fn press_outside_cad(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(orbit) = &mut self.orbit && matches!(event.button, MouseButton::Middle | MouseButton::Left)
        {
            orbit.buttons.press(event.button);
            orbit.buttons.cancel_click();
            self.stop_cad_pan(cx);
        }
    }

    /// @brief 가운데 단추를 누른 동안만 포인터 이동을 따른다.
    pub(in crate::orbit) fn move_cad_pan(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(orbit) = &mut self.orbit && orbit.pan.is_some()
        {
            if window.is_window_active() && event.pressed_button == Some(MouseButton::Middle)
            {
                orbit.follow_pointer(event.position);
            }
            else
            {
                orbit.pan = None;
            }
            cx.notify();
        }
    }

    /// @brief 마지막 이동 메시지가 생략돼도 놓은 위치를 한 번 반영한다.
    pub(in crate::orbit) fn release_cad_button(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(orbit) = &mut self.orbit
        {
            orbit.buttons.release(event.button);
            if event.button == MouseButton::Middle && orbit.pan.is_some()
            {
                if window.is_window_active()
                {
                    orbit.follow_pointer(event.position);
                }
                orbit.pan = None;
                cx.notify();
            }
        }
    }

    /// @brief 외부에서 놓은 단추는 다음 독립 입력을 막지 않도록 해제한다.
    pub(in crate::orbit) fn release_outside_cad(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(orbit) = &mut self.orbit
        {
            orbit.buttons.release(event.button);
            orbit.buttons.cancel_click();
            self.stop_cad_pan(cx);
        }
    }

    /// @brief 영역을 벗어나면 다시 진입해도 새로 누를 때까지 이동하지 않는다.
    pub(in crate::orbit) fn stop_cad_pan(&mut self, cx: &mut Context<Self>)
    {
        if let Some(orbit) = &mut self.orbit && orbit.pan.take().is_some()
        {
            cx.notify();
        }
    }
}
