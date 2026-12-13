//! @brief 파일 순서, 명시한 기준면의 범위와 다중 포트 채널 이동을 검사한다.

use super::{Links, Uuid, channel::{advance, channel_name}, links::duplicated};
use serde_json::json;
use std::collections::BTreeSet;

/// @brief 미지정 포트를 한 급전으로 취급하지 않고 같은 명시 급전만 중복으로 거부한다.
#[test]
fn two_unassigned_positions_are_distinct()
{
    let feed = Uuid::from_u128(110);
    assert_eq!(duplicated(&[None, Some(feed), None]), None);
    assert_eq!(duplicated(&[Some(feed), None, Some(feed)]), Some((0, 2)));
}

/// @brief 한 축에만 기준면을 연결하면 나머지 축의 기존 원문과 미정 상태를 각각 유지한다.
#[test]
fn partial_assignment_preserves_original_planes_and_unrecorded_values()
{
    let original = json!({"port_ids":["a","b","c"], "reference_planes":["원문 A","원문 B",null]});
    let links = Links
    {
        ids: vec![None, Some(Uuid::from_u128(110)), None],
        planes: vec![None, Some("시료 접점에서 1 mm".to_owned()), None],
    };
    assert!(links.explicit());
    assert_eq!(links.effective_planes(&original).unwrap().unwrap(),
        vec![Some("원문 A".to_owned()), Some("시료 접점에서 1 mm".to_owned()), None]);
    assert!(links.effective_planes(&json!({"port_ids":["a","b"]})).is_err());
}

/// @brief 설계 급전만 연결해도 원문 기준면을 직접 입력한 값으로 만들지 않는다.
#[test]
fn selecting_a_feed_does_not_claim_calibration()
{
    let links = Links { ids: vec![Some(Uuid::from_u128(110))], planes: vec![None] };
    let original = json!({"port_ids":["a"],"reference_planes":["파일의 기준면"]});
    assert_eq!(links.effective_planes(&original).unwrap(), None);
    assert!(!Links::default().explicit());
}

/// @brief 12포트의 144개 행렬 원소를 각각 한 번씩 선택하고 서로 다른 채널로 읽는다.
#[test]
fn large_matrix_keeps_both_axes_and_unambiguous_labels()
{
    let mut channel = [0, 0];
    let mut labels = BTreeSet::new();
    for column in 0..12
    {
        for row in 0..12
        {
            assert_eq!(channel, [row, column]);
            assert!(labels.insert(channel_name("S", channel, 12)));
            channel = advance(channel, 0, 12).unwrap();
        }
        channel = advance(channel, 1, 12).unwrap();
    }
    assert_eq!(channel, [0, 0]);
    assert_eq!(labels.len(), 144);
    assert!(labels.contains("S[1,11]") && labels.contains("S[11,1]"));
    assert_eq!(channel_name("S", [1, 0], 2), "S21");
    assert_eq!(channel_name("S", [0, 1], 2), "S12");
    assert!(advance(channel, 2, 12).is_none());
    assert!(advance([12, 0], 0, 12).is_none());
    assert!(advance(channel, 0, 0).is_none());
}
