//! @brief 가져오기 검토의 등록 경계와 좁은 작업 영역의 페이지 초점 이동을 검사한다.

use super::navigation::destination;
use super::review::{ReviewState, reviewed};
use serde_json::json;
use uuid::Uuid;

/// @brief 현재 프로젝트, 현재 편집 개정, 성공한 검토에만 등록을 허용한다.
#[test]
fn registration_requires_the_reviewed_project_and_revision()
{
    let project = Uuid::from_u128(1);
    let head = Uuid::from_u128(2);
    let other = Uuid::from_u128(3);
    let review = json!({"can_apply": true, "project_id": project, "revision_id": head});
    assert_eq!(reviewed(&review, false, project, head), ReviewState::Ready);
    assert_eq!(reviewed(&review, false, project, other), ReviewState::Stale);
    assert_eq!(reviewed(&review, false, other, head), ReviewState::Conflict);
    assert_eq!(reviewed(&review, true, project, other), ReviewState::Conflict);
    assert_eq!(reviewed(&review, true, project, head), ReviewState::Conflict);
}

/// @brief 거절된 원문과 누락된 검토 결과에 임의로 통과 상태를 부여하지 않는다.
#[test]
fn rejected_files_never_restore_as_ready()
{
    let project = Uuid::from_u128(1);
    let head = Uuid::from_u128(2);
    for review in [json!(null), json!({}), json!({"can_apply": false, "project_id": project, "revision_id": head})]
    {
        assert_eq!(reviewed(&review, false, project, head), ReviewState::Rejected);
    }
}

/// @brief 첫 표본과 끝 표본에서는 사라지지 않는 방향의 단추로 전환한다.
#[test]
fn first_and_last_pages_reverse_the_visible_focus()
{
    assert_eq!(destination(0, 9, 4, true), Some((4, true)));
    assert_eq!(destination(4, 9, 4, true), Some((8, false)));
    assert_eq!(destination(8, 9, 4, false), Some((4, false)));
    assert_eq!(destination(4, 9, 4, false), Some((0, true)));
    assert_eq!(destination(0, 8, 4, true), Some((4, false)));
    assert_eq!(destination(0, 13, 12, true), Some((12, false)));
}

/// @brief 빠른 반복 실행이나 빈 표에서 유효한 행 범위를 벗어나지 않는다.
#[test]
fn stale_page_actions_leave_the_selection_unchanged()
{
    assert_eq!(destination(0, 0, 4, true), None);
    assert_eq!(destination(0, 3, 4, true), None);
    assert_eq!(destination(0, 4, 4, false), None);
    assert_eq!(destination(8, 9, 4, true), None);
    assert_eq!(destination(8, 8, 4, false), None);
    assert_eq!(destination(0, 1, 0, true), None);
    assert_eq!(destination(usize::MAX - 1, usize::MAX, 4, true), None);
}
