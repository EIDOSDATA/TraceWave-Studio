//! @brief 이전 구간의 복사 명령이 재조회 뒤의 같은 개정으로 이어지지 않음을 확인한다.

use super::*;
use serde_json::json;

/// @brief 다음 구간이 있는 도체 이력을 만든다.
fn sample(offset: usize) -> Value
{
    let geometry = Uuid::from_u128(99);
    json!({"offset":offset, "next_offset":offset + 12, "rows":[
        {"revision_id":Uuid::from_u128(1), "desktop":{"geometry_id":geometry}},
        {"revision_id":Uuid::from_u128(2), "desktop":{"geometry_id":geometry}, "before":{"name":"이력 18"}}
    ]})
}

/// @brief 거절한 구간의 이전 선택과 복사 성공 안내를 지우고 재조회 전까지 탭 복귀로 해제하지 않는다.
#[test]
fn rejected_parent_clears_actions_until_explicit_retry()
{
    let mut records = Records::new();
    assert!(records.load(Request::Open, |offset| Ok(sample(offset))));
    assert!(records.load(Request::Older, |offset| Ok(sample(offset))));
    let change = Change::read(&records.page, 1).unwrap();
    assert!(records.choose(change));
    let token = records.selection.token;
    let mut output = Vec::new();
    assert_eq!(records.copy(token, change, |offset| Ok(sample(offset)), |item| output.push(item)),
        CopyOutcome::Copied);
    assert_eq!(output.len(), 1);
    assert!(records.selection.copied);
    assert!(records.load(Request::Older, |_| Err("부모 불일치".to_owned())));
    assert!(records.page.is_null());
    assert!(!records.selection.copied);
    assert!(records.choices.is_empty());
    for action in [Request::Open, Request::Newer, Request::Older]
    {
        assert!(!records.load(action, |_| panic!("자동 조회")));
    }
    assert_eq!(records.failure.as_deref(), Some("부모 불일치"));
    assert!(records.load(Request::Retry, |offset| Ok(sample(offset))));
    assert_eq!(records.offset, 0);
    assert!(records.failure.is_none());
    assert!(records.load(Request::Older, |offset| Ok(sample(offset))));
    assert_eq!(records.selection.index, 0);
    assert!(records.choose(change));
    assert_eq!(records.copy(token, change, |_| panic!("닫힌 원문"), |_| panic!("만료된 명령")),
        CopyOutcome::Ignored);
}

/// @brief 오류가 계속되면 재조회 명령만 남기고 보존 경계가 있는 정상 구간은 그대로 표시한다.
#[test]
fn unavailable_boundary_is_distinct_from_failed_read()
{
    let mut records = Records::new();
    assert!(records.load(Request::Open, |_| Err("첫 읽기 실패".to_owned())));
    assert!(records.load(Request::Retry, |_| Err("재조회 실패".to_owned())));
    assert_eq!(records.failure.as_deref(), Some("재조회 실패"));
    let mut page = sample(0);
    page["boundary_revision_id"] = json!(Uuid::from_u128(3));
    page["next_offset"] = Value::Null;
    assert!(records.load(Request::Retry, |_| Ok(page.clone())));
    assert_eq!(records.page, page);
    assert!(records.failure.is_none());
    assert!(records.destination(Request::Retry).is_none());
}

/// @brief 도체와 개정 번호가 그대로여도 원문이나 검증 결과가 달라지면 복사를 거절한다.
#[test]
fn copy_rechecks_the_source_before_writing()
{
    let mut replaced = sample(0);
    replaced["rows"][1]["before"]["name"] = json!("이력 17");
    for result in [Ok(replaced), Err("해시 불일치".to_owned())]
    {
        let mut records = Records::new();
        assert!(records.load(Request::Open, |offset| Ok(sample(offset))));
        let change = Change::read(&records.page, 1).unwrap();
        assert!(records.choose(change));
        let token = records.selection.token;
        assert_eq!(records.copy(token, change, |_| result, |_| panic!("원문 검증 전 복사")),
            CopyOutcome::Rejected);
        assert!(records.failure.is_some());
        assert!(records.page.is_null());
        assert!(!records.selection.copied);
        assert_ne!(records.selection.token, token);
    }
}

/// @brief 탭과 부모 구간을 왕복해도 현재 구간에 남아 있는 개정만 다시 선택한다.
#[test]
fn valid_return_restores_selection_and_rotates_commands()
{
    let mut records = Records::new();
    assert!(records.load(Request::Open, |offset| Ok(sample(offset))));
    assert!(records.choose(Change::read(&records.page, 1).unwrap()));
    let token = records.selection.token;
    for action in [Request::Older, Request::Newer, Request::Open]
    {
        assert!(records.load(action, |offset| Ok(sample(offset))));
    }
    assert_ne!(records.selection.token, token);
    assert_eq!(records.selection.index, 1);
    assert!(records.load(Request::Open, |offset|
    {
        let mut data = sample(offset);
        data["rows"][1]["revision_id"] = json!(Uuid::from_u128(55));
        Ok(data)
    }));
    assert_eq!(records.selection.index, 0);
}
