//! @brief 이동할 때 실제 편집 중인 목표를 먼저 확인하고 적용된 개정은 별도로 확인한다.

use super::{Comparison, Context, FocusHandle, Pane, TargetDeparture, Uuid, Workspace, compare_fields};
use super::super::applied::ReviewDetails;
use serde_json::Value;

/// @brief 목표의 삭제 대상, 입력 오류와 복귀 위치를 비교표와 함께 보관한다.
pub(in crate::workspace::target_band) struct BandReview
{
    pub(in crate::workspace::target_band) details: ReviewDetails,
    pub(super) focus: FocusHandle,
}

impl Workspace
{
    /// @brief 이전 적용 개정의 저장 여부와 무관하게 현재 열린 목표 초안을 먼저 비교한다.
    pub(in crate::workspace::target_band) fn band_review(&self, cx: &Context<Self>) -> Option<BandReview>
    {
        let band = self.target_band.as_ref().filter(|_| self.pane == Pane::TargetBand)?;
        let draft = band.draft.as_ref()?;
        let saved = if draft.compares_saved_target()
        {
            band.report.as_ref().map_or(&Value::Null, |value| &value["selection"]["fields"])
        }
        else
        {
            &Value::Null
        };
        let (comparisons, error, reason_only) = match draft.changes(cx)
        {
            Ok((updated, reason)) =>
            {
                let values = draft.review_frequencies(cx);
                let rows = compare_fields(saved, &updated, values, &reason);
                let reason_only = !reason.is_empty() && rows.len() == 1;
                (rows, None, reason_only)
            }
            Err(error) => (draft.incomplete_fields(saved, cx), Some(error.to_string()), false),
        };
        if comparisons.is_empty() && error.is_none()
        {
            return None;
        }
        let removal = draft.removal_target();
        let title = match super::super::field(saved, "name").as_str()
        {
            Some(name) if removal.is_none() => format!("목표 · {name}"),
            Some(_) => "목표 삭제".to_owned(),
            None => "새 목표".to_owned(),
        };
        Some(BandReview
        {
            details: ReviewDetails { title, removal, rows: comparisons, object_id: None, error },
            focus: draft.review_focus(reason_only, cx),
        })
    }

    /// @brief 개별 변경표가 없는 사본도 이전 저장 개정과 적용 개정의 차이를 확인한다.
    pub(super) fn leaving_revision(&self, action: TargetDeparture) -> Option<ReviewDetails>
    {
        if !action.saves_before_leaving()
        {
            return None;
        }
        let saved = self.project.saved_revision();
        let head = self.project.head();
        if let Some(details) = self.target_band.as_ref().and_then(|band| band.applied_review(saved, head))
        {
            return Some(details);
        }
        if let Some((title, rows, error)) = self.applied_review()
        {
            let object_id = self.pending_name.as_ref().and_then(|change| change.current_object(saved, head));
            return Some(ReviewDetails { title, rows, error, object_id, removal: None });
        }
        self.previous.as_ref()?;
        let row = revision_row(saved, head)?;
        Some(ReviewDetails
        {
            title: format!("작업 사본 · {}", self.title),
            rows: vec![row],
            object_id: None,
            removal: None,
            error: None,
        })
    }
}

/// @brief 확인할 적용 개정이 없을 때는 추가 단계를 만들지 않는다.
fn revision_row(saved: Uuid, head: Uuid) -> Option<Comparison>
{
    (saved != head).then(|| ("사본 개정".to_owned(), saved.to_string(), head.to_string()))
}

/// @brief 이전 개정을 먼저 표시하고 이미 저장된 사본은 그대로 복귀한다.
#[test]
fn adopted_copy_review_is_only_for_a_different_revision()
{
    let saved = Uuid::from_u128(101);
    let head = Uuid::from_u128(102);
    assert_eq!(revision_row(saved, saved), None);
    assert_eq!(revision_row(saved, head), Some(("사본 개정".to_owned(), saved.to_string(), head.to_string())));
}
