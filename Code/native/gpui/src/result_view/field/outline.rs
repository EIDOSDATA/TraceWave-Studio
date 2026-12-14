//! @brief XY 전계 셀에 맞춰 기판과 상면 도체의 원래 변만 잘라 그린다.

use super::PlaneImage;
use gpui::{Bounds, PathBuilder, Pixels, Window, point, px, rgb};
use serde_json::Value;

type Vertex = [f64; 2];
type Segment = [Vertex; 2];
type Region = [[f64; 2]; 2];

/// @brief 코어의 시트 윤곽 검증과 같은 전체 꼭짓점 한도를 적용한다.
const MAX_VERTICES: usize = 8192;
const INVALID: &str = "기판 또는 도체의 투영 좌표가 올바르지 않습니다. 계산 당시 형상을 확인하세요.";

/// @brief 화면 크기가 달라질 때도 같은 위치를 유지하도록 선분을 mm로 보관한다.
pub(super) struct Outline
{
    board: Vec<Segment>,
    copper: Vec<Segment>,
}

impl Outline
{
    /// @brief 한 점뿐인 축의 표시 폭은 실제 거리로 해석하지 않는다.
    pub(super) fn read(value: &Value, image: &PlaneImage) -> Result<Self, String>
    {
        if image.u.len() < 2 || image.v.len() < 2
        {
            return Err("두 축에 각각 두 점 이상 기록된 XY 단면을 선택하세요.".to_owned());
        }
        if value["frequency_hz"].as_f64() != Some(image.frequency_hz)
            || value["position_mm"].as_f64() != Some(image.position_mm)
        {
            return Err("투영할 형상의 기록 주파수 또는 단면 위치가 현재 표본과 다릅니다.".to_owned());
        }
        let axis = |edges: &[f64]| -> Result<[f64; 2], String>
        {
            Ok([*edges.first().ok_or(INVALID)?, *edges.last().ok_or(INVALID)?])
        };
        let roi = [axis(&image.u_edges)?, axis(&image.v_edges)?];
        let board: Region = serde_json::from_value(value["board_bounds_mm"].clone())
            .map_err(|_| INVALID.to_owned())?;
        if roi.iter().chain(&board).any(|[a, b]| a >= b || !(b - a).is_finite())
        {
            return Err(INVALID.to_owned());
        }
        let [[left, right], [bottom, top]] = board;
        let mut outline = Self { board: Vec::new(), copper: Vec::new() };
        let corners = [[left, bottom], [right, bottom], [right, top], [left, top]];
        append_edges(&mut outline.board, &corners, roi);
        let mut remaining = MAX_VERTICES;
        for sheet in nonempty(&value["sheets"])?
        {
            for polygon in nonempty(&sheet["polygons_mm"])?
            {
                let vertices = nonempty(polygon)?;
                remaining = remaining.checked_sub(vertices.len())
                    .ok_or("상면 도체의 꼭짓점 수가 투영 한도를 초과했습니다.")?;
                let points = vertices.iter().map(|vertex|
                {
                    let [x, y] = vertex.as_array()?.as_slice() else
                    {
                        return None;
                    };
                    Some([x.as_f64()?, y.as_f64()?])
                }).collect::<Option<Vec<_>>>().ok_or(INVALID)?;
                if points.len() < 3 || points.iter().any(|point| outside_board(*point, board))
                {
                    return Err(INVALID.to_owned());
                }
                append_edges(&mut outline.copper, &points, roi);
            }
        }
        if outline.board.is_empty() && outline.copper.is_empty()
        {
            return Err("선택한 전계 영역 안에 표시할 기판과 도체의 경계가 없습니다.".to_owned());
        }
        Ok(outline)
    }

    /// @brief 도체와 기판은 서로 다른 선 굵기와 테두리로 밝고 어두운 셀 위에서 구분한다.
    pub(super) fn paint(&self, image: &PlaneImage, window: &mut Window, bounds: Bounds<Pixels>)
    {
        let screen = |[x, y]: Vertex| point(image.x(bounds, x), image.y(bounds, y));
        for (lines, width, color) in [
            (&self.board, 3., 0xffffff), (&self.board, 1., 0x192a3d),
            (&self.copper, 4., 0x192a3d), (&self.copper, 2., 0xffcf55),
        ]
        {
            let mut path = PathBuilder::stroke(px(width));
            for &[a, b] in lines
            {
                let from = screen(a);
                let to = screen(b);
                if from != to
                {
                    path.move_to(from);
                    path.line_to(to);
                }
            }
            if let Ok(stroke) = path.build()
            {
                window.paint_path(stroke, rgb(color));
            }
        }
    }
}

/// @brief 누락된 형상 목록을 빈 투영으로 처리하지 않는다.
fn nonempty(value: &Value) -> Result<&[Value], String>
{
    value.as_array().filter(|items| !items.is_empty()).map(Vec::as_slice).ok_or_else(|| INVALID.to_owned())
}

/// @brief 기판 윤곽 검증과 같은 mm 오차만 허용한다.
fn outside_board(point: Vertex, board: Region) -> bool
{
    point.into_iter().zip(board).any(|(value, [min, max])|
    {
        !value.is_finite() || value < min - 1e-9 || value > max + 1e-9
    })
}

/// @brief 원본 다각형의 마지막 변을 먼저 정한 뒤 각 변을 별도로 자른다.
fn append_edges(target: &mut Vec<Segment>, points: &[Vertex], roi: Region)
{
    for (&a, &b) in points.iter().zip(points.iter().cycle().skip(1))
    {
        if let Some(segment) = clip(a, b, roi)
        {
            target.push(segment);
        }
    }
}

/// @brief 두 축에서 허용하는 선분 매개변수의 교집합을 구하고 점으로만 닿는 변은 그리지 않는다.
fn clip(a: Vertex, b: Vertex, roi: Region) -> Option<Segment>
{
    let mut enter: f64 = 0.;
    let mut leave: f64 = 1.;
    for (axis, [low, high]) in roi.into_iter().enumerate()
    {
        let step = b[axis] - a[axis];
        if step == 0.
        {
            if !(low..=high).contains(&a[axis])
            {
                return None;
            }
            continue;
        }
        let t0 = (low - a[axis]) / step;
        let t1 = (high - a[axis]) / step;
        enter = enter.max(t0.min(t1));
        leave = leave.min(t0.max(t1));
        if enter >= leave
        {
            return None;
        }
    }
    let at = |t: f64| -> Vertex
    {
        std::array::from_fn(|axis|
        {
            let [min, max] = roi[axis];
            (b[axis] - a[axis]).mul_add(t, a[axis]).clamp(min, max)
        })
    };
    let segment = [at(enter), at(leave)];
    (segment[0] != segment[1]).then_some(segment)
}

#[cfg(test)]
mod tests
{
    use super::{MAX_VERTICES, Outline, PlaneImage, append_edges, clip};
    use super::super::samples::Region;
    use serde_json::{Value, json};

    /// @brief 양 끝이 밖인 선분과 뒤집힌 대각선, 경계와 평행한 선분을 확인한다.
    #[test]
    fn clips_both_ends_and_keeps_direction()
    {
        let roi = [[1., 3.], [2., 4.]];
        assert_eq!(clip([4., 5.], [0., 1.], roi), Some([[3., 4.], [1., 2.]]));
        assert_eq!(clip([2., 1.], [2., 5.], roi), Some([[2., 2.], [2., 4.]]));
        assert_eq!(clip([0., 2.], [4., 2.], roi), Some([[1., 2.], [3., 2.]]));
        assert_eq!(clip([0., 1.], [4., 1.], roi), None);
        assert_eq!(clip([0., 3.], [1., 4.], roi), None);
        assert_eq!(clip([2., 3.], [2., 3.], roi), None);
    }

    /// @brief 잘린 도체가 영역 끝에서 임의의 세로선으로 닫히지 않는다.
    #[test]
    fn clipped_rectangle_does_not_gain_new_edges()
    {
        let mut lines = Vec::new();
        let shape = [[0., 2.], [4., 2.], [4., 3.], [0., 3.]];
        append_edges(&mut lines, &shape, [[1., 3.], [1., 4.]]);
        assert_eq!(lines, vec![[[1., 2.], [3., 2.]], [[3., 3.], [1., 3.]]]);
    }

    /// @brief 비균일 격자의 셀 경계와 투영 원본의 mm 좌표를 분리해 준비한다.
    fn full_image() -> (PlaneImage, Value)
    {
        let image = PlaneImage
        {
            dimensions: [3, 2],
            region: Region::full(3, 2),
            u: vec![1., 2., 4.],
            v: vec![1., 3.],
            u_edges: vec![0.5, 1.5, 3., 5.],
            v_edges: vec![0., 2., 4.],
            samples: Vec::new(),
            peak: None,
            frequency_hz: 2.5e9,
            position_mm: 2.,
        };
        let data = json!({"board_bounds_mm":[[0,6],[0,5]],"frequency_hz":2.5e9,"position_mm":2,
            "sheets":[{"polygons_mm":[[[0,1],[6,1],[6,3],[0,3]]]}]});
        (image, data)
    }

    /// @brief 첫 열이 잘려도 남은 첫 열의 왼쪽 경계는 생략한 이웃과의 중점이다.
    #[test]
    fn cropped_projection_uses_original_boundaries()
    {
        let (mut image, data) = full_image();
        image.region.u_start = 1;
        image.region.u_count = 2;
        image.u.remove(0);
        image.u_edges.remove(0);
        let outline = Outline::read(&data, &image).unwrap();
        assert_eq!(outline.board, vec![[[1.5, 0.], [5., 0.]]]);
        assert_eq!(outline.copper, vec![[[1.5, 1.], [5., 1.]], [[5., 3.], [1.5, 3.]]]);
    }

    /// @brief 실제 셀 가장자리와 단면을 사용하며 잘못된 입력은 일부만 표시하지 않는다.
    #[test]
    fn projection_uses_cell_edges_and_rejects_invalid_input()
    {
        let (mut image, data) = full_image();
        let outline = Outline::read(&data, &image).unwrap();
        assert_eq!(outline.board, vec![[[0.5, 0.], [5., 0.]]]);
        assert_eq!(outline.copper[0], [[0.5, 1.], [5., 1.]]);
        let mut broken = data.clone();
        broken["sheets"][0]["polygons_mm"][0] = json!(vec![[0, 1]; MAX_VERTICES + 1]);
        assert!(Outline::read(&broken, &image).is_err());
        broken["sheets"][0]["polygons_mm"][0] = json!([[0, 1], [7, 1], [0, 3]]);
        assert!(Outline::read(&broken, &image).is_err());
        image.position_mm = 1.;
        assert!(Outline::read(&data, &image).is_err());
        image.position_mm = 2.;
        image.u.truncate(1);
        assert!(Outline::read(&data, &image).is_err());
    }
}
