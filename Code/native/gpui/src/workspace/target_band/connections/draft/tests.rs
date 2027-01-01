//! @brief 기대 연결 초안에서 동명 도체, 중복 식별자와 미정 끝점을 구별한다.

use super::Pair;
use serde_json::{Value, json};

const FIRST: &str = "18e60288-2409-4493-a270-d04789d64c95";
const SECOND: &str = "78cd7e70-ee9b-41d8-ac84-cb5098c8bb47";

/// @brief 표시명이 같아도 ID가 다르면 중복이 아니며 화면과 접근성 이름에 식별 근거를 준다.
#[test]
fn same_names_have_distinct_visible_and_accessible_ids()
{
    let choices = json!({"objects":[{"value":FIRST,"label":"급전선"},{"value":SECOND,"label":"급전선"}]});
    let record = json!({"endpoints":[{"id":FIRST},{"id":SECOND}]});
    let pair = Pair::new(&record, choices["objects"].as_array().unwrap());
    assert_eq!(pair.duplicate(), None);
    for (side, id) in [FIRST, SECOND].into_iter().enumerate()
    {
        let (visible, spoken) = pair.endpoint(side, &choices);
        assert!(visible.contains(&format!("급전선 · {}", &id[..8])));
        assert!(spoken.contains(id));
        let (current, _) = pair.candidate(side, id, "급전선");
        let (opposite, _) = pair.candidate(1 - side, id, "급전선");
        assert!(current.contains("선택됨"));
        assert!(opposite.contains("와 같음"));
    }
}

/// @brief 식별자의 앞 여덟 자리까지 같으면 필터로 한 줄만 남아도 전체 ID로 구분한다.
#[test]
fn colliding_short_ids_stay_distinct_when_search_narrows()
{
    let other = "18e60288-ee9b-41d8-ac84-cb5098c8bb47";
    let objects = [json!({"value":FIRST}), json!({"value":other})];
    let pair = Pair::new(&Value::Null, &objects);
    for id in [FIRST, other]
    {
        let (visible, spoken) = pair.candidate(0, id, "선");
        assert!(visible.contains(id));
        assert_eq!(visible, spoken);
    }
}

/// @brief 두 쪽 중 실제로 바꾼 쪽에만 초점을 돌리고 교정하는 즉시 중복을 해제한다.
#[test]
fn duplicate_tracks_the_edited_side_even_after_reselection()
{
    for side in [0, 1]
    {
        let mut pair = Pair::new(&Value::Null, &[]);
        pair.select(1 - side, FIRST);
        pair.select(side, SECOND);
        assert_eq!(pair.duplicate(), None);
        pair.select(side, FIRST);
        pair.select(1 - side, FIRST);
        assert_eq!(pair.duplicate(), Some(side));
        pair.select(side, SECOND);
        assert_eq!(pair.duplicate(), None);
    }
}

/// @brief 양쪽 다 미정이거나 한 쪽에만 도체를 선택했을 때 중복을 표시하지 않는다.
#[test]
fn missing_terminals_are_not_equal_conductors()
{
    let mut pair = Pair::new(&Value::Null, &[]);
    assert_eq!(pair.duplicate(), None);
    pair.select(0, FIRST);
    assert_eq!(pair.duplicate(), None);
    pair.select(1, FIRST);
    assert_eq!(pair.duplicate(), Some(1));
    pair.select(0, "");
    assert_eq!(pair.duplicate(), None);
    assert_eq!(pair.endpoint(0, &Value::Null).0, "대상 A · 미정");
}

/// @brief 같은 규칙을 재편집하거나 어느 한쪽 선택창이 열리면 적용과 취소를 모두 차단한다.
#[test]
fn edit_actions_belong_to_the_open_draft_only()
{
    let old = uuid::Uuid::new_v4();
    let current = uuid::Uuid::new_v4();
    assert!(super::edit_allowed(current, None, current));
    assert!(!super::edit_allowed(current, None, old));
    for side in 0..2
    {
        let picker = Some((side, uuid::Uuid::new_v4()));
        assert!(!super::edit_allowed(current, picker, current));
        assert!(!super::edit_allowed(current, picker, old));
    }
}

/// @brief 최초 거절 뒤 사유만 교정하면 경고가 사라지고 조합 도중에 다시 생기지 않는다.
#[test]
fn reason_feedback_follows_the_committed_input_after_rejection()
{
    assert!(super::reason_issue(false, Some("")).is_none());
    for invalid in ["", "   ", "분리\0확인", &"분".repeat(513)]
    {
        assert!(super::reason_issue(true, Some(invalid)).is_some());
    }
    assert!(super::reason_issue(true, None).is_none());
    assert!(super::reason_issue(true, Some("접촉 경로를 분리로 변경")).is_none());
    assert!(super::reason_issue(true, Some(&"분".repeat(512))).is_none());
}
