//! @brief 절단평면을 옆에서 볼 때 같은 위치에 겹친 파선이 서로의 빈틈을 메우지 않게 한다.

use super::Vertex;

#[cfg(test)]
mod tests;

/// @brief 정투영된 평행사변형의 가장 긴 대각선과 두 끝점 사이의 화면 거리를 구한다.
fn longest_diagonal(corners: &[Vertex; 4]) -> (Vertex, Vertex, f64)
{
    let diagonal = |a: Vertex, b: Vertex| (a, b, (b.x - a.x).hypot(b.y - a.y));
    let first = diagonal(corners[0], corners[2]);
    let second = diagonal(corners[1], corners[3]);
    if first.2 >= second.2
    {
        first
    }
    else
    {
        second
    }
}

/// @brief 깊이와 무관하게 화면에서 한 직선으로 겹치는 경우만 양 끝을 한 번 잇는다.
/// @details 창 경계로 자르기 전에 투영한 네 점을 비교한다. 거리는 화면 단위이며 모델의 공차와 무관하다.
pub(super) fn segments(corners: [Vertex; 4]) -> impl Iterator<Item = (Vertex, Vertex)>
{
    let mut edges = std::array::from_fn::<_, 4, _>(|i| (corners[i], corners[(i + 1) % 4]));
    let (a, b, length) = longest_diagonal(&corners);
    let count = if !length.is_finite() || length == 0.
        || corners.iter().any(|p| !p.x.is_finite() || !p.y.is_finite())
    {
        0
    }
    else
    {
        let dx = (b.x - a.x) / length;
        let dy = (b.y - a.y) / length;
        let tolerance = 1e-7_f64.max(32. * f64::EPSILON * length);
        if corners.iter().all(|p| ((p.y - a.y) * dx - (p.x - a.x) * dy).abs() <= tolerance)
        {
            edges[0] = (a, b);
            1
        }
        else
        {
            4
        }
    };
    edges.into_iter().take(count)
}
