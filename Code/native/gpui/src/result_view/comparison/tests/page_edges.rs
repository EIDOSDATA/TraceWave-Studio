//! @brief 복소 표본과 조건표의 조회 경계, 중복 명령과 재조회 목적지를 검증한다.

use super::{Pages, Request, json, page_target};

/// @brief 끝 쪽 첫 번호는 남은 행 수와 무관하며 방향은 이전과 다음 두 값만 쓴다.
#[test]
fn last_page_uses_the_query_size_and_keeps_the_return_direction()
{
    for (conditions, total, next, last) in [
        (false, 24, 8, 16), (false, 202, 8, 200), (false, 1001, 8, 1000),
        (true, 65, 32, 64), (true, 96, 32, 64), (true, 129, 32, 128),
    ]
    {
        let mut pages = Pages::new();
        let first = json!({"offset":0, "next_offset":next, "total":total});
        pages.finish(conditions, Request::FIRST, Ok((first.clone(), Vec::new())));
        let end = pages.requests()[3].unwrap();
        assert_eq!(end, Request { offset: last, direction: Some(1) });
        let final_page = json!({"offset":last, "next_offset":null, "total":total});
        pages.finish(conditions, end, Ok((final_page, Vec::new())));
        assert_eq!(page_target(&pages.page, end.direction.unwrap()), Some(0));
        let start = pages.requests()[2].unwrap();
        assert_eq!(start, Request { offset: 0, direction: Some(0) });
        assert_eq!(page_target(&first, start.direction.unwrap()), Some(1));
        assert!(pages.requests()[3].is_none());
    }
}

/// @brief 바로 앞뒤에 있는 쪽과 같거나 빈 결과라면 같은 목적지를 두 번 노출하지 않는다.
#[test]
fn boundary_buttons_only_offer_distinct_reachable_pages()
{
    let mut pages = Pages::new();
    assert_eq!(pages.requests(), [None; 4]);
    for (conditions, total, offset, next, expected) in [
        (false, 0, 0, None, [None, None, None, None]),
        (false, 1, 0, None, [None, None, None, None]),
        (true, 60, 0, Some(32), [None, Some(32), None, None]),
        (true, 60, 32, None, [Some(0), None, None, None]),
        (false, 24, 8, Some(16), [Some(0), Some(16), None, None]),
        (false, 202, 16, Some(24), [Some(8), Some(24), Some(0), Some(200)]),
        (false, 1001, 992, Some(1000), [Some(984), Some(1000), Some(0), None]),
    ]
    {
        let page = json!({"offset":offset, "next_offset":next, "total":total});
        pages.finish(conditions, Request::FIRST, Ok((page, Vec::new())));
        assert_eq!(pages.requests().map(|request| request.map(|value| value.offset)), expected);
    }
}

/// @brief 원본 확인에 실패한 뒤에도 이전 선택과 재시도할 끝 쪽을 별개로 보존한다.
#[test]
fn failed_jump_preserves_the_marker_and_retries_the_exact_last_page()
{
    let mut pages = Pages::new();
    let first = json!({"offset":0, "next_offset":8, "total":1001});
    pages.finish(false, Request::FIRST, Ok((first.clone(), Vec::new())));
    pages.marker = 7;
    let end = pages.requests()[3].unwrap();
    let generation = pages.generation;
    pages.finish(false, end, Err("E_HASH".to_owned()));
    assert_ne!(pages.generation, generation);
    assert_eq!(pages.page, first);
    assert_eq!(pages.marker, 7);
    let retry = pages.failure.as_ref().unwrap().0;
    assert_eq!(retry, Request { offset: 1000, direction: Some(1) });
    let last = json!({"offset":1000, "next_offset":null, "total":1001});
    pages.finish(false, retry, Ok((last, Vec::new())));
    assert_eq!(pages.marker, 0);
    assert!(pages.failure.is_none());
    assert_eq!(pages.requests()[0].unwrap().offset, 992);
}
