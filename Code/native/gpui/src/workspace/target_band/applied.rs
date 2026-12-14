//! @brief 목표를 적용한 뒤 다른 화면으로 이동해도 저장 전까지 같은 비교표를 사용한다.

use super::{TargetBandView, Uuid};
use crate::workspace::input_review::Comparison;

/// @brief 초점과 편집기 수명에 의존하지 않는 확인 내용만 보관한다.
#[derive(Clone)]
pub(super) struct ReviewDetails
{
    pub(super) title: String,
    pub(super) rows: Vec<Comparison>,
    pub(super) object_id: Option<Uuid>,
    pub(super) removal: Option<String>,
    pub(super) error: Option<String>,
}

impl TargetBandView
{
    /// @brief 저장본과 현재 개정이 모두 맞을 때만 적용 당시의 목표를 다시 표시한다.
    pub(super) fn applied_review(&self, saved: Uuid, head: Uuid) -> Option<ReviewDetails>
    {
        if !is_pending(self.revision, self.pending, saved, head)
        {
            return None;
        }
        Some(details(self.pending_change.as_ref(), self.pending_constraints, self.pending_selection, saved, head))
    }
}

/// @brief 저장이 끝났거나 다른 편집으로 교체된 개정에는 이전 비교표를 붙이지 않는다.
fn is_pending(base: Uuid, applied: Option<Uuid>, saved: Uuid, head: Uuid) -> bool
{
    base == saved && saved != head && applied == Some(head)
}

/// @brief 제약은 별도로 적용하므로 열어 둔 성능 기준 초안과 섞지 않는다.
fn details(change: Option<&ReviewDetails>, constraints: bool, target: Option<Uuid>, saved: Uuid, head: Uuid)
    -> ReviewDetails
{
    if !constraints && let Some(change) = change
    {
        let mut review = change.clone();
        if review.removal.is_none()
        {
            review.object_id = target;
        }
        return review;
    }
    let title = if constraints { "목표 제약" } else { "목표 변경" };
    ReviewDetails
    {
        title: title.to_owned(),
        rows: vec![("개정".to_owned(), saved.to_string(), head.to_string())],
        object_id: target,
        removal: None,
        error: None,
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 적용한 후 저장 전까지의 동일한 두 개정만 유효하다.
    #[test]
    fn only_the_applied_head_and_its_saved_base_can_be_reviewed()
    {
        let saved = Uuid::from_u128(1);
        let head = Uuid::from_u128(2);
        let other = Uuid::from_u128(3);
        assert!(is_pending(saved, Some(head), saved, head));
        assert!(!is_pending(saved, Some(head), head, head));
        assert!(!is_pending(saved, Some(head), saved, other));
        assert!(!is_pending(saved, Some(head), other, head));
        assert!(!is_pending(saved, None, saved, head));
        assert!(!is_pending(head, Some(head), head, head));
    }

    /// @brief 단위만 바꾼 값과 적용 사유를 모두 표시한다.
    #[test]
    fn display_precision_and_reason_survive_navigation()
    {
        let target = Uuid::from_u128(10);
        let change = ReviewDetails
        {
            title: "목표 · 안테나".to_owned(),
            rows: vec![
                ("시작 주파수".to_owned(), "0.80 GHz".to_owned(), "800 MHz".to_owned()),
                ("변경 사유".to_owned(), "—".to_owned(), "단위 확인".to_owned()),
            ],
            object_id: None,
            removal: None,
            error: None,
        };
        let review = details(Some(&change), false, Some(target), Uuid::from_u128(1), Uuid::from_u128(2));
        assert_eq!(review.object_id, Some(target));
        assert_eq!(review.rows, change.rows);
        assert_eq!(review.title, change.title);
    }

    /// @brief 삭제 대상은 이름과 식별자를 한 번만 보여 주며 제약에는 이전 삭제 기록을 쓰지 않는다.
    #[test]
    fn deletion_and_constraints_do_not_share_rows()
    {
        let target = Uuid::from_u128(10);
        let saved = Uuid::from_u128(1);
        let head = Uuid::from_u128(2);
        let change = ReviewDetails
        {
            title: "목표 삭제".to_owned(),
            rows: vec![("변경 사유".to_owned(), "—".to_owned(), "중복".to_owned())],
            object_id: None,
            removal: Some(format!("수신 · ID {target}")),
            error: None,
        };
        let removed = details(Some(&change), false, Some(target), saved, head);
        assert_eq!(removed.removal, change.removal);
        assert_eq!(removed.object_id, None);
        let rules = details(Some(&change), true, Some(target), saved, head);
        assert_eq!(rules.object_id, Some(target));
        assert_eq!(rules.removal, None);
        assert_eq!(rules.rows, [("개정".to_owned(), saved.to_string(), head.to_string())]);
    }
}
