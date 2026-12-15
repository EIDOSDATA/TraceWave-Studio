//! @brief 필터 이전 번호와 표시 위치가 다를 때도 원본의 치수와 출처를 유지하는지 검사한다.

use super::{Value, destination, matching};

/// @brief 같은 PDF에서 가져온 두 카드를 각기 다른 원본 번호와 해시로 찾는다.
#[test]
fn shared_document_keeps_distinct_cards()
{
    let cards: Vec<Value> = serde_json::from_str(include_str!("../../../../../../src/project/template/cards.json")).unwrap();
    let visible = matching(&cards, "an1088");
    assert_eq!(visible, [4, 5]);
    let first = destination(&visible, None, "down").unwrap();
    let last = destination(&visible, None, "up").unwrap();
    assert_eq!(destination(&visible, Some(first), "down"), Some(last));
    assert_eq!(destination(&visible, Some(last), "up"), Some(first));
    assert_eq!(cards[first]["evidence"]["geometry_id"], "G008");
    assert_eq!(cards[last]["evidence"]["geometry_id"], "G009");
    assert_eq!(cards[first]["evidence"]["sha256"], cards[last]["evidence"]["sha256"]);
    assert_ne!(cards[first]["content_hash"], cards[last]["content_hash"]);
}

/// @brief 숨은 카드와 빈 목록에는 진입할 수 없고 양 끝은 반복 입력으로 순환하지 않는다.
#[test]
fn filtered_edges_and_empty_results()
{
    for key in ["up", "down", "home", "end"]
    {
        assert_eq!(destination(&[], None, key), None);
        assert_eq!(destination(&[1, 4], Some(2), key), None);
        assert_eq!(destination(&[4], Some(4), key), Some(4));
    }
    assert_eq!(destination(&[1, 4], Some(1), "up"), Some(1));
    assert_eq!(destination(&[1, 4], Some(4), "down"), Some(4));
    assert_eq!(destination(&[1, 4], Some(1), "end"), Some(4));
    assert_eq!(destination(&[1, 4], Some(4), "home"), Some(1));
}

/// @brief 검색 중에는 커서 이동과 편집 명령이 카드 선택으로 바뀌지 않는다.
#[test]
fn leave_text_navigation_to_search()
{
    for key in ["home", "end", "left", "right", "enter", "escape", "tab", "한"]
    {
        assert_eq!(destination(&[4, 5], None, key), None);
    }
}
