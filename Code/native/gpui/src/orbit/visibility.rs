//! @brief 깊이가 엇갈리는 면도 실제로 그린 픽셀의 몸체를 선택하도록 표시 구간을 공유한다.

use super::{Bounds, Pixels, Point, Triangle, Vertex, point, px};
use gpui::size;

/// @brief 물리 픽셀 기준으로 오른쪽 끝을 포함하지 않는 수평 구간이다.
struct Span
{
    left: i32,
    right: i32,
    body: usize,
}

pub(super) struct Visibility
{
    pub(super) scale: f32,
    top: i32,
    rows: Vec<Vec<Span>>,
}

impl Visibility
{
    /// @brief 한 줄의 깊이만 유지하고 화면 밖에 있는 삼각형은 건너뛴다.
    pub(super) fn new(bounds: Bounds<Pixels>, scale: f32, mut faces: Vec<Triangle>) -> Self
    {
        let snap = |value: Pixels| (f32::from(value) * scale).round() as i32;
        let left = snap(bounds.left());
        let right = snap(bounds.right());
        let top = snap(bounds.top());
        let bottom = snap(bounds.bottom());
        let mut rows = Vec::new();
        let mut line = vec![(f64::NEG_INFINITY, usize::MAX); (right - left).max(0) as usize];
        for face in &mut faces
        {
            for vertex in &mut face.vertices
            {
                vertex.x = vertex.x * f64::from(scale) - f64::from(left);
                vertex.y *= f64::from(scale);
            }
            face.vertices.sort_by(|a, b| a.y.total_cmp(&b.y));
        }
        faces.sort_by(|a, b| a.vertices[0].y.total_cmp(&b.vertices[0].y));
        let mut pending = faces.iter().peekable();
        let mut active = Vec::<&Triangle>::new();
        for y in top..bottom
        {
            let center = f64::from(y) + 0.5;
            while let Some(face) = pending.next_if(|face| face.vertices[0].y <= center)
            {
                active.push(face);
            }
            active.retain(|face| face.vertices[2].y > center);
            if active.is_empty()
            {
                rows.push(Vec::new());
                continue;
            }
            line.fill((f64::NEG_INFINITY, usize::MAX));
            for face in &active
            {
                fill_row(face, center, &mut line);
            }
            let mut spans = Vec::new();
            let mut cursor = left;
            for run in line.chunk_by(|a, b| a.1 == b.1)
            {
                let end = cursor + run.len() as i32;
                let body = run[0].1;
                if body != usize::MAX
                {
                    spans.push(Span { left: cursor, right: end, body });
                }
                cursor = end;
            }
            rows.push(spans);
        }
        Self { scale, top, rows }
    }

    /// @brief 표시와 선택 모두 같은 배율, 같은 가림 판정 및 픽셀 경계를 사용한다.
    pub(super) fn hit(&self, position: Point<Pixels>) -> Option<usize>
    {
        let x = (f32::from(position.x) * self.scale).floor() as i32;
        let y = (f32::from(position.y) * self.scale).floor() as i32;
        let row = self.rows.get((y - self.top) as usize)?;
        row.iter().find(|span| span.left <= x && x < span.right).map(|span| span.body)
    }

    /// @brief 몸체의 선택 색 변경에는 깊이 계산을 반복하지 않는다.
    pub(super) fn paint(&self, mut draw: impl FnMut(Bounds<Pixels>, usize))
    {
        let logical = |pixel: i32| px(pixel as f32 / self.scale);
        for (index, row) in self.rows.iter().enumerate()
        {
            let y = logical(self.top + index as i32);
            for span in row
            {
                let origin = point(logical(span.left), y);
                let extent = size(logical(span.right - span.left), logical(1));
                draw(Bounds::new(origin, extent), span.body);
            }
        }
    }
}

/// @brief 변과 픽셀 중심선의 두 교점 사이에서 깊이를 보간한다. 같은 깊이는 원본 순서로 결정한다.
fn fill_row(face: &Triangle, y: f64, row: &mut [(f64, usize)])
{
    let [a, b, c] = face.vertices;
    let at = |start: Vertex, end: Vertex|
    {
        let ratio = (y - start.y) / (end.y - start.y);
        let x = start.x + (end.x - start.x) * ratio;
        let depth = start.depth + (end.depth - start.depth) * ratio;
        (x, depth)
    };
    let mut left = at(a, c);
    let mut right = if y < b.y
    {
        at(a, b)
    }
    else
    {
        at(b, c)
    };
    if left.0 > right.0
    {
        std::mem::swap(&mut left, &mut right);
    }
    let first = ((left.0 - 0.5).ceil() as usize).min(row.len());
    let end = ((right.0 - 0.5).ceil() as usize).min(row.len());
    if first >= end
    {
        return;
    }
    let slope = (right.1 - left.1) / (right.0 - left.0);
    let mut depth = left.1 + slope * (first as f64 + 0.5 - left.0);
    for pixel in &mut row[first..end]
    {
        if depth > pixel.0 || (depth == pixel.0 && face.body < pixel.1)
        {
            *pixel = (depth, face.body);
        }
        depth += slope;
    }
}
