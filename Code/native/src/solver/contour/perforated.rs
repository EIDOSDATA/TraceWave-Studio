//! @brief 원본 평면 도체의 구멍을 보존하는 PEC 분할과 Yee 격자 검증이다.

use super::{Contour, MAX_POLYGON_SET_VERTICES, MAX_VERTICES, Point, TOLERANCE_MM,
    any_yee_edge, distance, edges, intersects, on_edge, twice_area};
use crate::{Error, Result};

/// @brief 외곽·구멍이 만나는 높이에서 도체를 분할해 단일 PEC의 구멍을 남긴다.
pub(in crate::solver) fn perforated_region(outer: Contour, holes: Vec<Contour>, mesh: &[Vec<f64>; 3]) -> Result<Vec<Contour>>
{
    let count = outer.vertices.len() + holes.iter().map(|hole| hole.vertices.len()).sum::<usize>();
    if count > MAX_VERTICES
    {
        return Err(Error::Resource("외곽과 구멍의 원본 꼭짓점 합계는 512개 이하여야 합니다."));
    }
    for (index, hole) in holes.iter().enumerate()
    {
        if !outer.contains(hole.vertices[0]) || edges(&hole.vertices).any(|(a, b)| {
            edges(&outer.vertices).any(|(c, d)| intersects(a, b, c, d))
        })
        {
            return Err(Error::Geometry("평면 도체의 구멍은 외곽과 접촉 없이 안쪽에 있어야 합니다."));
        }
        if holes[..index].iter().any(|previous| previous.touches(hole))
        {
            return Err(Error::Geometry("평면 도체의 구멍끼리 접촉하거나 겹칠 수 없습니다."));
        }
    }
    let loops = std::iter::once(&outer).chain(&holes);
    let mut levels = loops.clone().flat_map(|contour| contour.vertices.iter().map(|point| point[1])).collect::<Vec<_>>();
    levels.sort_by(f64::total_cmp);
    levels.dedup();
    let outlines = loops.flat_map(|contour| edges(&contour.vertices)).filter(|(a, b)| a[1] != b[1]).collect::<Vec<_>>();
    let material_area = (twice_area(&outer.vertices).abs()
        - holes.iter().map(|hole| twice_area(&hole.vertices).abs()).sum::<f64>()) * 0.5;
    let mut emitted = 0;
    let mut regions = Vec::new();
    let span = (outer.bounds[1][0] - outer.bounds[0][0]).max(outer.bounds[1][1] - outer.bounds[0][1]);
    for limits in levels.windows(2)
    {
        let low = limits[0];
        let high = limits[1];
        let middle = low + (high - low) * 0.5;
        let mut active = outlines.iter().copied().filter(|(a, b)| a[1].min(b[1]) < middle && middle < a[1].max(b[1]))
            .collect::<Vec<_>>();
        active.sort_by(|&left, &right| x_at(left, middle).total_cmp(&x_at(right, middle)));
        if active.len() % 2 != 0
        {
            return Err(Error::Geometry("평면 도체의 경계를 높이별로 완전히 짝지을 수 없습니다."));
        }
        for pair in active.chunks_exact(2)
        {
            let (left, right) = (pair[0], pair[1]);
            let mut vertices = vec![[x_at(left, low), low], [x_at(right, low), low],
                [x_at(right, high), high], [x_at(left, high), high]];
            vertices.dedup_by(|a, b| distance(*a, *b) <= TOLERANCE_MM);
            if vertices.len() > 1 && distance(vertices[0], *vertices.last().expect("분할의 마지막 꼭짓점이 필요합니다.")) <= TOLERANCE_MM
            {
                vertices.pop();
            }
            if vertices.len() < 3 || twice_area(&vertices) <= TOLERANCE_MM.powi(2)
            {
                continue;
            }
            emitted += vertices.len();
            if emitted > MAX_POLYGON_SET_VERTICES
            {
                return Err(Error::Resource("구멍을 분할한 도체 다각형의 꼭짓점 수가 상한을 넘었습니다."));
            }
            regions.push(Contour::new(vertices)?);
        }
    }
    let observed = regions.iter().map(|part| twice_area(&part.vertices)).sum::<f64>() * 0.5;
    if regions.is_empty() || (observed - material_area).abs() > (TOLERANCE_MM * span * 8.).max(material_area * 1e-10)
    {
        return Err(Error::Geometry("분할한 도체의 면적이 원본 외곽에서 구멍을 뺀 면적과 다릅니다."));
    }
    for hole in holes
    {
        let mut open_edges = 0;
        let resolved = any_yee_edge(mesh, hole.bounds, |point| {
            if hole.contains(point) && !edges(&hole.vertices).any(|(a, b)| on_edge(a, b, point))
                && !regions.iter().any(|region| region.contains(point))
            {
                open_edges += 1;
            }
            open_edges >= 2
        });
        if !resolved
        {
            return Err(Error::Geometry("평면 도체의 명시 구멍을 고정 Yee 격자로 해상할 수 없습니다."));
        }
    }
    Ok(regions)
}

fn x_at((a, b): (Point, Point), y: f64) -> f64
{
    a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn a_perforated_region_keeps_its_area_and_open_edges()
    {
        let make_outer = || Contour::new(vec![[0.,0.],[6.,0.],[6.,6.],[0.,6.]]).unwrap();
        let make_hole = || Contour::new(vec![[2.,2.],[4.,2.],[3.,5.]]).unwrap();
        let xy = vec![0.,1.,2.,3.,4.,5.,6.];
        let mesh = [xy.clone(), xy, vec![0.,1.,2.]];
        let result = perforated_region(make_outer(), vec![make_hole()], &mesh).unwrap();
        let area = result.iter().map(|part| twice_area(&part.vertices)).sum::<f64>() * 0.5;
        assert!((area - 33.).abs() < 1e-9);
        assert!(result.iter().all(|part| !part.contains([3.,3.])));
        assert!(result.iter().any(|part| part.contains([1.,1.])));
        assert!(matches!(perforated_region(make_outer(), vec![make_hole(), make_hole()], &mesh), Err(Error::Geometry(_))));
    }
}
