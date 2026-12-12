//! @brief 원본 경계의 진행 순서와 닫힌 셸 내부의 모서리 사용을 대조한다.

use super::entities::{Data, forward, read, refs};
use super::geometry;
use std::collections::{BTreeMap, BTreeSet};

/// @brief 면 경계의 반전 전, EDGE_LOOP에 기록된 모서리 방향과 끝점이다.
pub(super) struct Edge
{
    pub curve: usize,
    pub start: usize,
    pub end: usize,
    pub forward: bool,
}

/// @brief 표본의 면마다 경계 하나와 네 변이 있는지 확인한다.
fn boundary(data: &Data, face: usize) -> (Vec<Edge>, bool)
{
    let face_ids = refs(read(data, face, "ADVANCED_FACE"));
    assert_eq!(face_ids.len(), 2);
    let bound = read(data, face_ids[0], "FACE_BOUND");
    let ring = read(data, refs(bound)[0], "EDGE_LOOP");
    let mut edges = Vec::new();
    for id in refs(ring)
    {
        let oriented = read(data, id, "ORIENTED_EDGE");
        let curve = refs(oriented)[0];
        let points = refs(read(data, curve, "EDGE_CURVE"));
        let start = usize::from(!forward(oriented));
        edges.push(Edge
        {
            curve,
            start: points[start],
            end: points[1 - start],
            forward: forward(oriented),
        });
    }
    assert_eq!(edges.len(), 4);
    (edges, forward(bound))
}

/// @brief 배치와 부피 대조에서도 같은 경계 순회를 사용한다.
pub(super) fn vertices(data: &Data, shell: usize) -> BTreeSet<usize>
{
    let mut ids = BTreeSet::new();
    for face in refs(read(data, shell, "CLOSED_SHELL"))
    {
        let (edges, _) = boundary(data, face);
        ids.extend(edges.iter().map(|edge| edge.start));
    }
    ids
}

/// @brief 개별 루프가 마지막에서 처음까지 끊김 없이 이어지는지 확인한다.
fn connected(edges: &[Edge]) -> bool
{
    !edges.is_empty() && edges.iter().zip(edges.iter().cycle().skip(1)).all(|(a, b)| a.end == b.start)
}

/// @brief 한 셸 안에서 모서리 하나를 서로 다른 두 면이 반대 방향으로 쓰는지 확인한다.
fn balanced(uses: &[(usize, bool)]) -> bool
{
    matches!(uses, [(left, a), (right, b)] if left != right && a != b)
}

/// @brief 동일 부품의 다른 배치나 다른 셸의 모서리로 상쇄하지 않는다.
pub(super) fn verify(data: &Data, expected_shells: usize, expected_cylinders: usize)
{
    let mut faces = BTreeSet::new();
    let mut curves = BTreeSet::new();
    let mut cylinders = 0;
    let mut shells = 0;
    for (id, shell) in data.iter().filter(|(_, text)| text.starts_with("CLOSED_SHELL("))
    {
        shells += 1;
        let mut uses = BTreeMap::<usize, Vec<(usize, bool)>>::new();
        let members = refs(shell);
        assert_eq!(members.len(), 6);
        for face in members
        {
            assert!(faces.insert(face), "면 중복 #{face}");
            let (edges, aligned) = boundary(data, face);
            assert!(connected(&edges), "면 #{face} 경계 단절");
            for edge in &edges
            {
                uses.entry(edge.curve).or_default().push((face, edge.forward == aligned));
            }
            let surface = refs(&data[&face])[1];
            let same = forward(&data[&face]) == aligned;
            geometry::verify(data, surface, &edges, same);
            cylinders += usize::from(data[&surface].starts_with("CYLINDRICAL_SURFACE("));
        }
        assert_eq!(uses.len(), 12);
        for (curve, incidences) in uses
        {
            assert!(curves.insert(curve), "셸 사이에 공유한 모서리 #{curve}");
            assert!(balanced(&incidences), "셸 #{id} 모서리 #{curve} 사용 {incidences:?}");
        }
    }
    let count = |kind: &str| data.values().filter(|text| text.starts_with(kind)).count();
    assert_eq!(shells, expected_shells);
    assert_eq!(faces.len(), count("ADVANCED_FACE("));
    assert_eq!(curves.len(), count("EDGE_CURVE("));
    assert_eq!(cylinders, expected_cylinders);
    println!("셸 {shells}, 평면 {}, 원통면 {cylinders}, 모서리 {}", faces.len() - cylinders, curves.len());
}

/// @brief 경계의 마지막 끊김과 한쪽 누락, 중복, 같은 방향 사용을 각각 검출한다.
#[test]
fn reject_incomplete_or_repeated_edge_use()
{
    assert!(balanced(&[(1, true), (2, false)]));
    assert!(!balanced(&[(1, true)]));
    assert!(!balanced(&[(1, true), (1, false)]));
    assert!(!balanced(&[(1, true), (2, true)]));
    assert!(!balanced(&[(1, true), (2, false), (3, true)]));
    let edge = |start, end| Edge { curve: start, start, end, forward: true };
    assert!(connected(&[edge(1, 2), edge(2, 3), edge(3, 1)]));
    assert!(!connected(&[edge(1, 2), edge(2, 3), edge(3, 4)]));
}
