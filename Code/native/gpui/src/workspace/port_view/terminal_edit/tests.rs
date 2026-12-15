//! @brief 같은 이름의 급전 도체와 미완성 신규 입력에서 비교표, 초점과 후보 범위를 검증한다.

use super::{PAGE_SIZE, Uuid, actions::visible_choice, departure::{compare, description, rejected_field}};
use super::super::edit::departure::Field;

/// @brief 도체 이름이 같아도 ID가 바뀐 단자만 표시하고 원래 ID로 되돌리면 확인을 생략한다.
#[test]
fn compares_ids_and_ignores_a_restored_pair()
{
    let names = [1, 2, 3].map(|id| description(Some(Uuid::from_u128(id)), "접지"));
    let before = [names[0].clone(), names[1].clone()];
    let after = [names[0].clone(), names[2].clone()];
    let (rows, focus, composing) = compare(None, &before, &after, [1, 2], None).unwrap();
    assert_eq!(rows, vec![("반환 단자".to_owned(), names[1].clone(), names[2].clone())]);
    assert_eq!(focus, 2);
    assert!(!composing);
    assert!(compare(None, &before, &before, [1, 2], None).is_none());
}

/// @brief 새 급전 이름만 입력해도 원문을 보호하고 누락된 신호 단자 오류로 복귀한다.
#[test]
fn new_name_survives_an_incomplete_pair()
{
    let blank = [None, None].map(|id| description(id, "미정"));
    let name = || Some(Field::choice("포트 표시 이름", "P2", " 한글 급전 ", 0));
    let (rows, focus, _) = compare(name(), &blank, &blank, [1, 2], None).unwrap();
    assert_eq!(rows[0].2, " 한글 급전 ");
    assert_eq!(focus, 0);
    let issue = rejected_field(Some(" 한글 급전 "), [None; 2], [None; 2]);
    assert_eq!(compare(name(), &blank, &blank, [1, 2], Some(issue)).unwrap().1, 1);
}

/// @brief 이름, 누락된 반환, 기존 양단 중복을 각각 해당 입력으로 연결한다.
#[test]
fn rejected_pair_points_to_the_affected_side()
{
    let first = Some(Uuid::from_u128(1));
    let second = Some(Uuid::from_u128(2));
    assert_eq!(rejected_field(Some(" "), [None; 2], [None; 2]), 0);
    assert_eq!(rejected_field(Some("P2"), [None; 2], [first, None]), 2);
    assert_eq!(rejected_field(None, [first, second], [second; 2]), 1);
    assert_eq!(rejected_field(None, [first, second], [first; 2]), 2);
}

/// @brief 목록에서 이전 쪽과 다음 쪽의 후보를 현재 쪽의 명령으로 실행하지 않는다.
#[test]
fn list_selection_is_limited_to_the_page()
{
    let items: Vec<_> = (0..=PAGE_SIZE).map(|index| (Uuid::from_u128(index as u128), "도체".to_owned())).collect();
    assert!(visible_choice(&items, 0, items[PAGE_SIZE - 1].0));
    assert!(!visible_choice(&items, 0, items[PAGE_SIZE].0));
    assert!(visible_choice(&items, PAGE_SIZE, items[PAGE_SIZE].0));
    assert!(!visible_choice(&items, PAGE_SIZE, items[0].0));
}
