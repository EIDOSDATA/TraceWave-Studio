//! @brief 비균일 Yee 격자의 셀 경계를 그리기와 포인터 선택에 공통으로 적용한다.

use super::PlaneImage;
use gpui::{Bounds, Pixels, Point, Window, fill, point, px, rgb, size};

#[cfg(test)]
mod tests;

/// @brief 이웃 표본의 중간점을 경계로 삼고 양 끝은 반 칸씩 연장한다.
pub(super) fn edges(coordinates: &[f64]) -> Option<Vec<f64>>
{
    let first = *coordinates.first()?;
    let last = *coordinates.last()?;
    let low_gap = coordinates.get(1).map_or(1., |value| value - first);
    let high_gap = coordinates.iter().rev().nth(1).map_or(1., |value| last - value);
    let edges: Vec<_> = std::iter::once(first - low_gap / 2.)
        .chain(coordinates.windows(2).map(|pair| f64::midpoint(pair[0], pair[1])))
        .chain([last + high_gap / 2.]).collect();
    if coordinates.windows(2).any(|span| span[0] >= span[1])
        || edges.iter().any(|edge| !edge.is_finite())
        || edges.windows(2).any(|span| span[0] >= span[1])
    {
        return None;
    }
    Some(edges)
}

pub(super) fn heat(level: f64) -> gpui::Rgba
{
    let level = level.clamp(0., 1.);
    let channel = |first, last| (first + (last - first) * level) as u32;
    rgb(channel(225., 14.) << 16 | channel(237., 99.) << 8 | channel(249., 177.))
}

impl PlaneImage
{
    /// @brief 잘라낸 한 칸도 이웃과의 실제 경계로 축척을 맞추고 원문부터 한 점인 축만 16 DIP로 표시한다.
    fn scale(&self, bounds: Bounds<Pixels>, axis: usize) -> f64
    {
        if self.dimensions[axis] == 1
        {
            return 16.;
        }
        let limits = [(&self.u_edges, bounds.size.width), (&self.v_edges, bounds.size.height)];
        limits.into_iter().zip(self.dimensions).filter(|(_, count)| *count > 1)
            .map(|((edges, pixels), _)| f64::from(pixels - px(20.)) / (edges[edges.len() - 1] - edges[0]))
            .reduce(f64::min).unwrap_or(1.).max(0.)
    }

    pub(super) fn x(&self, bounds: Bounds<Pixels>, coordinate: f64) -> Pixels
    {
        let center = f64::midpoint(self.u_edges[0], self.u_edges[self.u.len()]);
        bounds.center().x + px(((coordinate - center) * self.scale(bounds, 0)) as f32)
    }

    pub(super) fn y(&self, bounds: Bounds<Pixels>, coordinate: f64) -> Pixels
    {
        let center = f64::midpoint(self.v_edges[0], self.v_edges[self.v.len()]);
        bounds.center().y - px(((coordinate - center) * self.scale(bounds, 1)) as f32)
    }

    /// @brief 단면 밖의 여백을 누르면 현재 마커를 유지한다.
    pub(super) fn pick(&self, bounds: Bounds<Pixels>, pointer: Point<Pixels>) -> Option<usize>
    {
        let u = self.u_edges.windows(2).position(|span|
        {
            self.x(bounds, span[0]) <= pointer.x && pointer.x <= self.x(bounds, span[1])
        })?;
        let v = self.v_edges.windows(2).position(|span|
        {
            self.y(bounds, span[1]) <= pointer.y && pointer.y <= self.y(bounds, span[0])
        })?;
        Some(v * self.u.len() + u)
    }

    /// @brief 원본의 유한한 크기만 색으로 표시하고 나머지 셀은 회색으로 구분한다.
    pub(super) fn paint(&self, window: &mut Window, bounds: Bounds<Pixels>, marker: usize,
        outline: Option<&super::outline::Outline>)
    {
        let x: Vec<_> = self.u_edges.iter().map(|edge| self.x(bounds, *edge)).collect();
        let y: Vec<_> = self.v_edges.iter().map(|edge| self.y(bounds, *edge)).collect();
        let maximum = self.peak.map(|peak| peak.magnitude);
        for (v, row) in self.samples.chunks_exact(self.u.len()).enumerate()
        {
            let bottom = y[v];
            let top = y[v + 1];
            for (u, sample) in row.iter().enumerate()
            {
                let color = match (sample.magnitude, maximum)
                {
                    (Some(value), Some(peak)) if peak > 0. => heat(value / peak),
                    (Some(_), _) => heat(0.),
                    _ => rgb(0xb9bec6),
                };
                let cell = Bounds::new(point(x[u], top), size(x[u + 1] - x[u], bottom - top));
                window.paint_quad(fill(cell, color));
            }
        }
        if let Some(lines) = outline
        {
            lines.paint(self, window, bounds);
        }
        let u = marker % self.u.len();
        let v = marker / self.u.len();
        let center = point(self.x(bounds, self.u[u]), self.y(bounds, self.v[v]));
        window.paint_quad(fill(Bounds::new(center - point(px(5.), px(5.)), size(px(10.), px(10.))), rgb(0xffffff)));
        window.paint_quad(fill(Bounds::new(center - point(px(3.), px(3.)), size(px(6.), px(6.))), rgb(0x20344c)));
    }
}
