//! @brief 해시를 고정한 AP242 다섯 건의 조립 배치와 상자 치수를 439의 광선 기록과 대조한다.

use super::entities::{Data, read, refs, vertex, xyz};
use super::rays;
use super::topology::vertices;

type Point = [f64; 3];
type Link = [usize; 3];

/// @brief 표현의 길이 단위만 추적한다. 제품명이나 조립 이름으로 단위를 추측하지 않는다.
fn millimeters(data: &Data, representation: usize) -> f64
{
    let context = *refs(&data[&representation]).last().unwrap();
    let units = data[&context].split_once("GLOBAL_UNIT_ASSIGNED_CONTEXT((").unwrap().1;
    let ids = refs(units.split_once("))").unwrap().0);
    let lengths: Vec<_> = ids.iter().filter(|id| data[id].contains("LENGTH_UNIT()")).collect();
    assert_eq!(lengths.len(), 1);
    let unit = &data[lengths[0]];
    const MM: &str = "(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))";
    if unit == MM
    {
        return 1.0;
    }
    assert!(unit.starts_with("(CONVERSION_BASED_UNIT('inch',#"));
    let measure = read(data, refs(unit)[0], "LENGTH_MEASURE_WITH_UNIT");
    assert_eq!(data[&refs(measure)[0]], MM);
    let value = measure.split_once("LENGTH_MEASURE(").unwrap().1.split_once(')').unwrap().0;
    let scale: f64 = value.parse().unwrap();
    assert_eq!(scale, 25.4);
    scale
}

/// @brief 기준축을 유지하거나 Z축으로 90도 회전하는 시험 배치만 허용한다.
fn frame(data: &Data, id: usize) -> (Point, bool)
{
    let [position, z, x]: Link = refs(read(data, id, "AXIS2_PLACEMENT_3D")).try_into().unwrap();
    assert_eq!(xyz(data, z), [0.0, 0.0, 1.0]);
    let [a, b, c] = xyz(data, x);
    assert_eq!(c, 0.0);
    let rotated = a.abs() < 1e-12 && b == 1.0;
    assert!(rotated || (a == 1.0 && b == 0.0));
    (xyz(data, position), rotated)
}

/// @brief 한 단계의 좌표 변환을 적용한다. 부모 좌표계의 원점 이동량은 이미 mm다.
fn place(data: &Data, [child, parent, transform]: Link, points: &mut [Point])
{
    let axes = refs(read(data, transform, "ITEM_DEFINED_TRANSFORMATION"));
    assert_eq!(axes.len(), 2);
    assert_eq!(refs(&data[&child])[0], axes[0]);
    assert_eq!(frame(data, axes[0]), ([0.0; 3], false));
    assert!(refs(read(data, parent, "SHAPE_REPRESENTATION")).contains(&axes[1]));
    assert_eq!(millimeters(data, parent), 1.0);
    let (origin, rotated) = frame(data, axes[1]);
    for point in points
    {
        let [x, y, z] = *point;
        if rotated
        {
            *point = [-y, x, z];
        }
        for axis in 0..3
        {
            point[axis] += origin[axis];
        }
    }
}

/// @brief 상자의 여덟 꼭짓점과 부품 원점을 부모 조립까지 올린다. 공유 정의는 배치마다 다시 읽는다.
fn placed_box(data: &Data, links: &[Link], mut link: Link) -> (Point, Point, Point, f64)
{
    let part = link[0];
    let shape = read(data, part, "ADVANCED_BREP_SHAPE_REPRESENTATION");
    let solid = read(data, refs(shape)[1], "MANIFOLD_SOLID_BREP");
    let shell = refs(solid)[0];
    let scale = millimeters(data, part);
    let mut points = vec![[0.0; 3]];
    for id in vertices(data, shell)
    {
        points.push(vertex(data, id).map(|v| v * scale));
    }
    assert_eq!(points.len(), 9);
    for depth in 0..2
    {
        place(data, link, &mut points);
        let mut parents = links.iter().filter(|candidate| candidate[0] == link[1]);
        let Some(&parent) = parents.next() else
        {
            break;
        };
        assert!(depth == 0 && parents.next().is_none());
        link = parent;
    }
    let low: Point = std::array::from_fn(|i| points[1..].iter().map(|p| p[i]).reduce(f64::min).unwrap());
    let high: Point = std::array::from_fn(|i| points[1..].iter().map(|p| p[i]).reduce(f64::max).unwrap());
    let mut corners = 0_u8;
    for point in &points[1..]
    {
        let mut index = 0;
        for i in 0..3
        {
            if (point[i] - high[i]).abs() <= 1e-6
            {
                index |= 1 << i;
            }
            else
            {
                assert!((point[i] - low[i]).abs() <= 1e-6);
            }
        }
        corners |= 1 << index;
    }
    assert_eq!(corners, 0xff);
    let volume = (0..3).map(|i| high[i] - low[i]).product();
    (points[0], low, high, volume)
}

/// @brief 보정한 BRL-CAD의 광선 교점과 비교한다. 독립된 기판과 원호 몸체는 조립 관계에 없다.
pub(super) fn verify(data: &Data, name: &str, samples: &[rays::Sample])
{
    let links: Vec<Link> = data.values()
        .filter(|value| value.starts_with("(REPRESENTATION_RELATIONSHIP("))
        .map(|value| refs(value).try_into().unwrap())
        .collect();
    let leaves = links.iter().filter(|link| data[&link[0]].starts_with("ADVANCED_BREP_SHAPE_REPRESENTATION("));
    let boxes: Vec<_> = leaves.map(|&link| placed_box(data, &links, link)).collect();
    assert_eq!(boxes.len(), 2);
    let nested = matches!(name, "korean-source" | "korean-tracewave");
    assert_eq!(links.len(), 2 + usize::from(nested));
    assert_eq!(links[links.len() - 1][0] == links[links.len() - 2][0], nested);
    let origins = match name
    {
        "mixed-tracewave" | "mixed-source" => [[0.0; 3], [20.0, 0.0, 0.0]],
        "mixed-export" => [[70.0, 5.0, 6.0], [70.0, 25.0, 6.0]],
        "korean-source" => [[0.0, 8.0, 2.0], [20.0, 8.0, 2.0]],
        "korean-tracewave" => [[67.0, 5.0, 8.0], [67.0, 25.0, 8.0]],
        _ => panic!("검증 대상이 아닌 조립 {name}"),
    };
    let reference: Vec<_> = samples.iter().filter(|sample| sample.case == name).collect();
    assert_eq!(reference.len(), boxes.len());
    for (((origin, low, high, volume), expected), sample) in boxes.into_iter().zip(origins).zip(reference)
    {
        assert!((0..3).all(|i| (origin[i] - expected[i]).abs() <= 1e-6), "{name} {origin:?}");
        rays::verify(sample, low, high, volume);
    }
}
