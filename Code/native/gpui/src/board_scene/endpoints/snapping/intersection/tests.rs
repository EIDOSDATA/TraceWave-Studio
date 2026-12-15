//! @brief 화면에 가깝더라도 유한 선분 내부가 만나지 않으면 교차점으로 채택하지 않는다.

use super::{Anchor, Coordinate, Curve, Segment, Uuid, crossings};

/// @brief 교차 판정 자체를 시험할 때는 모든 예시를 포함하는 반경을 사용한다.
fn segment(id: u128, a: Coordinate, b: Coordinate) -> Segment
{
    Segment::near(Uuid::from_u128(id), Curve::Line([a, b]), [0., 0.], 100.).unwrap()
}

/// @brief 양쪽 진행 방향이 달라도 동일한 사선 교차점 하나와 두 원본의 식별자가 남는다.
#[test]
fn diagonals_produce_one_interior_point_in_either_direction()
{
    for (a, b) in [([0., 0.], [8., 4.]), ([8., 4.], [0., 0.])]
    {
        let lines = [segment(1, a, b), segment(2, [0., 6.], [4., -4.])];
        let mut hits = crossings(&lines);
        let (point, anchor) = hits.next().unwrap();
        assert_eq!(point, [2., 1.]);
        assert!(anchor == Anchor::Intersection { first: Uuid::from_u128(1), second: Uuid::from_u128(2) });
        assert!(hits.next().is_none());
    }
}

/// @brief 평행선, 공선, 끝에서 닿는 선과 연장선은 새 좌표 근거가 될 수 없다.
#[test]
fn excludes_extensions_shared_ends_and_non_unique_crossings()
{
    let base = segment(1, [0., 0.], [4., 0.]);
    for other in [
        segment(2, [1., 1.], [4., 1.]),
        segment(3, [1., 0.], [5., 0.]),
        segment(4, [4., 0.], [5., 1.]),
        segment(5, [2., -1.], [2., 0.]),
        segment(6, [5., -1.], [5., 1.]),
        segment(7, [2., 2.], [2., 1.]),
    ]
    {
        assert!(base.crossing(&other).is_none());
        assert!(other.crossing(&base).is_none());
    }
}

/// @brief 긴 대각선의 경계 상자 안에 있더라도 포인터와 먼 도체는 쌍 비교를 피한다.
#[test]
fn only_nearby_nonzero_segments_enter_pair_search()
{
    let near = |line| Segment::near(Uuid::nil(), Curve::Line(line), [0., 0.], 0.25);
    assert!(near([[0., 0.], [0., 0.]]).is_none());
    assert!(near([[1., 0.], [2., 0.]]).is_none());
    assert!(near([[-1., 0.25], [2., 0.25]]).is_some());
    let count = (0..1000).filter_map(|index|
    {
        let offset = f64::from(index);
        near([[-1000., -1000. + offset], [1000., 1000. + offset]])
    }).count();
    assert_eq!(count, 1);
}

/// @brief 소수 좌표의 끝점 접촉은 어느 방향에서 계산해도 내부 교차점이 아니다.
#[test]
fn decimal_endpoint_contact_keeps_endpoint_priority()
{
    for (a, b) in [([0., 0.], [1., 1.]), ([1., 1.], [0., 0.])]
    {
        let base = segment(1, a, b);
        for (c, d) in [([0.1, 0.2], [0.4, 0.4]), ([0.4, 0.4], [0.1, 0.2])]
        {
            let touching = segment(2, c, d);
            assert!(base.crossing(&touching).is_none());
            assert!(touching.crossing(&base).is_none());
        }
        let passing = segment(3, [0.1, 0.2], [0.4, 0.3999999]);
        assert!(base.crossing(&passing).is_some());
        assert!(passing.crossing(&base).is_some());
    }
}
