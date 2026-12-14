//! @brief 원래 한 점인 축과 비균일 격자에서 선택한 한 칸의 축척과 포인터 범위를 대조한다.

use super::{Bounds, PlaneImage, edges, point, px, size};
use super::super::samples::Region;

/// @brief 비균일한 두 축의 중앙 표본은 셀 경계의 정중앙에 놓이지 않는다.
fn cropped_cell() -> PlaneImage
{
    PlaneImage
    {
        dimensions: [3, 3],
        region: Region { u_start: 1, u_count: 1, v_start: 1, v_count: 1 },
        u: vec![1.],
        v: vec![2.],
        u_edges: edges(&[0., 1., 6.]).unwrap()[1..=2].to_vec(),
        v_edges: edges(&[-2., 2., 4.]).unwrap()[1..=2].to_vec(),
        samples: Vec::new(),
        peak: None,
        frequency_hz: 2.5e9,
        position_mm: 2.,
    }
}

/// @brief 3 mm 정사각형을 100 DIP씩 그릴 때 표본 좌표와 양 끝 클릭 범위를 검사한다.
#[test]
fn cropped_cell_preserves_physical_scale_and_offset()
{
    let image = cropped_cell();
    let bounds = Bounds::new(point(px(0.), px(0.)), size(px(620.), px(320.)));
    let marker = point(image.x(bounds, image.u[0]), image.y(bounds, image.v[0]));
    assert_eq!(marker, point(px(210.), px(110.)));
    assert_eq!(image.pick(bounds, marker), Some(0));
    let pick = |x, y| image.pick(bounds, point(px(x), px(y)));
    assert_eq!(pick(160., 10.), Some(0));
    assert_eq!(pick(460., 310.), Some(0));
    assert_eq!(pick(159., 10.), None);
    assert_eq!(pick(460., 311.), None);
}

/// @brief 가로 전체가 한 점이면 세로만 물리 축척을 적용하고 가로 표식 폭은 16 DIP로 유지한다.
#[test]
fn original_single_point_axis_remains_a_symbol()
{
    let mut image = cropped_cell();
    image.dimensions[0] = 1;
    image.region.u_start = 0;
    image.u_edges = edges(&image.u).unwrap();
    let bounds = Bounds::new(point(px(0.), px(0.)), size(px(120.), px(320.)));
    assert_eq!(image.x(bounds, image.u[0]), px(60.));
    assert_eq!(image.y(bounds, image.v[0]), px(110.));
    assert_eq!(image.pick(bounds, point(px(52.), px(10.))), Some(0));
    assert_eq!(image.pick(bounds, point(px(68.), px(310.))), Some(0));
    assert_eq!(image.pick(bounds, point(px(69.), px(110.))), None);
}
