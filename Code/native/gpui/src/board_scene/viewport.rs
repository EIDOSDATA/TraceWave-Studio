//! @brief 도면 배율과 중심 이동을 창별로 관리하고 표시와 좌표 입력에 같은 투영을 제공한다.

use super::{Coordinate, Drawing, Projection};
use gpui::{Bounds, Pixels, Point};

#[cfg(test)]
mod tests;

/// @brief 기판 중심에서의 변위를 모델 단위로 보존해 창 크기가 달라져도 같은 위치를 바라본다.
#[derive(Clone, Copy)]
pub(crate) struct Viewport
{
    zoom: f64,
    offset_mm: Coordinate,
}

impl Default for Viewport
{
    fn default() -> Self
    {
        Self { zoom: 1.0, offset_mm: [0.0, 0.0] }
    }
}

impl Viewport
{
    /// @brief 도구 모음에 표시할 전체 보기 대비 배율을 반환한다.
    pub(crate) fn zoom(&self) -> f64
    {
        self.zoom
    }

    /// @brief 그림, 격자, 도체와 단자 선택에 동일한 화면 중심을 적용한다.
    pub(crate) fn projection(&self, drawing: &Drawing, bounds: Bounds<Pixels>) -> Projection
    {
        let mut projection = drawing.projection(bounds, self.zoom);
        projection.center[0] += self.offset_mm[0];
        projection.center[1] += self.offset_mm[1];
        projection
    }

    /// @brief 도구 모음과 휠에 같은 배율 간격과 상하한을 적용한다.
    pub(crate) fn zoom_by(&mut self, steps: f64)
    {
        if steps.is_finite()
        {
            self.zoom = (self.zoom * 1.25_f64.powf(steps)).clamp(0.25, 16.0);
        }
    }

    /// @brief 포인터 아래 기판 좌표를 고정한 채 배율을 변경한다.
    pub(crate) fn zoom_at(&mut self, drawing: &Drawing, bounds: Bounds<Pixels>, point: Point<Pixels>, steps: f64)
    {
        let anchor = self.projection(drawing, bounds).model(point);
        self.zoom_by(steps);
        self.place_anchor(drawing, bounds, anchor, point);
    }

    /// @brief 현재 중심에 보이는 기판 지점을 지정한 화면 거리만큼 이동한다.
    pub(crate) fn pan_by(&mut self, drawing: &Drawing, bounds: Bounds<Pixels>, delta: Point<Pixels>)
    {
        let origin = bounds.center();
        let anchor = self.projection(drawing, bounds).model(origin);
        self.place_anchor(drawing, bounds, anchor, origin + delta);
    }

    /// @brief 첫 누름 또는 확대 직전의 기준점을 현재 포인터에 맞춘다. 화면의 Y축 반전은 역투영에 맡긴다.
    pub(crate) fn place_anchor(&mut self, drawing: &Drawing, bounds: Bounds<Pixels>, anchor: Coordinate, point: Point<Pixels>)
    {
        let current = self.projection(drawing, bounds).model(point);
        self.offset_mm[0] += anchor[0] - current[0];
        self.offset_mm[1] += anchor[1] - current[1];
    }
}
