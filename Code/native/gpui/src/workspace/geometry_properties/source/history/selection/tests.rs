//! @brief 같은 위치의 다른 변경을 선택하거나 복사하지 않도록 검수한다.

use super::*;
use serde_json::json;

/// @brief 첫 행을 공유하는 도체와 부모 구간을 실제 개정으로 구분한다.
fn page() -> Value
{
    let geometry = Uuid::from_u128(99);
    json!({"offset":0, "rows":[
        {"revision_id":Uuid::from_u128(1), "desktop":{"geometry_id":geometry}},
        {"revision_id":Uuid::from_u128(2), "desktop":{"geometry_id":geometry}}
    ]})
}

/// @brief 같은 행 번호와 같은 단축 표기만으로는 다른 도체나 다른 개정을 열지 못한다.
#[test]
fn old_row_cannot_follow_a_new_page_or_revision()
{
    let mut data = page();
    let first = Change::read(&data, 0).unwrap();
    assert_eq!(first.selected(&data, 0), Some(&data["rows"][0]));
    assert!(first.selected(&data, 1).is_none());
    data["offset"] = json!(12);
    assert!(first.selected(&data, 0).is_none());
    data["offset"] = json!(0);
    data["rows"][0]["revision_id"] = json!(Uuid::from_u128(3));
    assert!(first.selected(&data, 0).is_none());
    data["rows"][0]["revision_id"] = json!(first.revision);
    data["rows"][0]["desktop"]["geometry_id"] = json!(Uuid::from_u128(98));
    assert!(first.selected(&data, 0).is_none());
}

/// @brief 빈 페이지, 사라진 행과 식별자가 손상된 행에는 복사와 복귀 명령을 연결하지 않는다.
#[test]
fn incomplete_rows_do_not_expose_change_actions()
{
    let mut data = page();
    assert!(Change::read(&Value::Null, 0).is_none());
    assert!(Change::read(&data, 2).is_none());
    data["rows"][0]["revision_id"] = json!("비어 있음");
    data["rows"][1]["desktop"]["geometry_id"] = Value::Null;
    assert!(Change::read(&data, 0).is_none());
    assert!(Change::read(&data, 1).is_none());
}

/// @brief 시스템 클립보드를 건드리지 않고 원문 직렬화와 선택 변경 후 안내 해제를 대조한다.
#[test]
fn copying_requires_the_same_visible_change_and_clears_on_selection()
{
    let mut data = page();
    data["rows"][0]["before"] = json!({"name":"변경 전", "width":0.000127});
    data["rows"][0]["after"] = json!({"name":"변경 후", "width":0.000127});
    let first = Change::read(&data, 0).unwrap();
    let second = Change::read(&data, 1).unwrap();
    let mut selection = Selection::new(0);
    let token = selection.token;
    let mut captured = Vec::new();
    assert!(selection.copy(token, first, &data, |item| captured.push(item.text().unwrap())));
    assert_eq!(captured, [serde_json::to_string_pretty(&data["rows"][0]).unwrap()]);
    selection.select(0);
    assert!(selection.copied);
    selection.select(1);
    assert!(!selection.copied);
    assert!(!selection.copy(token, first, &data, |_| panic!("이전 행 복사")));
    assert!(!selection.copy(token, second, &data, |_| panic!("다른 행 복사")));
    selection.select(0);
    assert!(!selection.copied);
    assert!(!selection.copy(token, first, &data, |_| panic!("이미 닫은 상세 복사")));
    let new_token = selection.token;
    assert!(selection.current(new_token, first, &data).is_some());
    assert!(selection.current(token, first, &data).is_none());
}
