//! @brief 주파수와 순번, 선형 차이, 미평가와 쪽 이동을 검증한다.

use super::*;
use crate::result_view::comparison::paging::{Pages, Request};
use gpui::{point, px, size};
use serde_json::json;

/// @brief dB 크기 그래프에서도 복소 S 차이는 선형이다.
#[test]
fn linear_difference_and_network_units()
{
    let row = json!({"difference_ri":[-0.125,0.0625]});
    for (kind, unit, label) in [("S", "1", "선형"), ("Z", "ohm", "Ω"), ("Y", "S", "S")]
    {
        let page = json!({"parameter_kind":kind,"unit":unit});
        assert_eq!(outcome(&page, &row), format!("복소 차이 B−A ({label}) · -1.25000000e-1 +6.25000000e-2j"));
    }
}

/// @brief 주파수 부재로 차이를 계산하지 못한 행은 영으로 바꾸지 않는다.
#[test]
fn skipped_point_displays_the_reason()
{
    let row = json!({"difference_ri":null,"reason":"같은 주파수가 없습니다."});
    assert_eq!(outcome(&Value::Null, &row), "차이 미평가 · 같은 주파수가 없습니다.");
}

/// @brief 균일하지 않은 주파수는 축의 실거리로 선택하고 범례 클릭은 무시한다.
#[test]
fn nearest_frequency_is_not_the_nearest_ordinal()
{
    let rows = [1., 1.125, 1.5, 1.75, 2.].map(|hz| json!({"frequency_hz":hz}));
    let bounds = Bounds::new(point(px(20.), px(10.)), size(px(400.), px(80.)));
    let pick = |x| nearest(&rows, bounds, point(px(x), px(30.)));
    assert_eq!(pick(55.), Some(1));
    assert_eq!(pick(220.), Some(2));
    assert_eq!(pick(416.), Some(4));
    assert_eq!(pick(8.), None);
    assert_eq!(nearest(&[], bounds, point(px(220.), px(30.))), None);
}

/// @brief 조회 실패 시 보존된 쪽과 선택은 함께 남고 새 쪽을 받으면 첫 표본부터 읽는다.
#[test]
fn page_and_marker_change_together()
{
    let mut pages = Pages::new();
    let page = json!({"offset":0,"points":[{"left_index":0},{"left_index":1}]});
    pages.finish(false, Request::FIRST, Ok((page.clone(), Vec::new())));
    pages.marker = 1;
    let next = Request { offset: 8, direction: Some(1) };
    pages.finish(false, next, Err("E_HASH".to_owned()));
    assert_eq!(pages.page, page);
    assert_eq!(pages.marker, 1);
    pages.finish(false, next, Ok((json!({"offset":8,"points":[{"left_index":8}]}), Vec::new())));
    assert_eq!(pages.marker, 0);
}
