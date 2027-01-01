//! @brief 측정 기록 입력이 바뀌면 이전 검토 요약과 적용 명령을 함께 만료한다.

use super::super::navigation::trigger;
use super::{Draft, Input, Review, Tab, Workspace, apply_click, cancel, control, review_click};
use gpui::{Context, Div, Stateful, Window, div, prelude::*, rgb};
use serde_json::Value;
use uuid::Uuid;

/// @brief 편집 중인 초안과 검토 회차를 구분한다. 같은 값을 다시 검토해도 이전 명령은 재사용하지 않는다.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ActionVisit
{
    command: Uuid,
    page: Uuid,
    review: Option<Uuid>,
    has_review: bool,
}

/// @brief 미완성 입력이나 한글 조합 중에는 먼저 확정한 값을 적용할 수 없다.
fn needs_review(review: &Review, current: Option<&Value>) -> bool
{
    current != Some(&review.input)
}

impl Draft
{
    /// @brief 별도 확정 단계 없이 검토에 바로 사용하는 입력만 관찰한다.
    fn inputs(&self) -> impl Iterator<Item = &Input>
    {
        [&self.name, &self.reason, &self.averages, &self.start, &self.stop]
            .into_iter()
            .chain(self.text_inputs.iter())
            .chain(self.quantities.inputs())
            .chain(self.calibration_ports.inputs())
    }

    /// @brief 초점 이동만으로 검토를 지우거나 이전 초안의 알림으로 새 초안을 바꾸지 않는다.
    pub(super) fn watch_inputs(&mut self, cx: &mut Context<Workspace>)
    {
        let command = self.command;
        let watches = self.inputs().map(|input| input.observe_change(cx, move |workspace, cx|
        {
            let changed = workspace.update_results(|view, _|
            {
                let measurement = &mut view.measurement;
                if let Some(draft) = &mut measurement.editor
                    && draft.command == command
                {
                    if let Some(review) = &draft.review
                        && needs_review(review, draft.input(cx).ok().as_ref())
                    {
                        draft.review = None;
                        measurement.notice = None;
                        return true;
                    }
                    return draft.clear_corrected_range(cx) || draft.quantities.clear_corrected(cx);
                }
                false
            });
            if changed == Some(true)
            {
                cx.notify();
            }
        })).collect();
        self.input_watches = watches;
    }

    /// @brief 첫 입력과 앞서 검토한 내용을 다시 검토해야 하는 상태를 구분한다.
    pub(super) fn needs_recheck(&self) -> bool
    {
        self.review_id.is_some() && self.review.is_none()
    }

    pub(super) fn action_visit(&self) -> ActionVisit
    {
        ActionVisit
        {
            command: self.command,
            page: self.page_id,
            review: self.review_id,
            has_review: self.review.is_some(),
        }
    }

    /// @brief 현재 검토의 동작만 노출하고 기존 자동화 이름과 키보드 순서를 유지한다.
    pub(super) fn actions(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let visit = self.action_visit();
        let review = if self.needs_recheck()
        {
            "기록 다시 검토"
        }
        else
        {
            "기록 검토"
        };
        let cancel_label = if self.is_import()
        {
            "기록 입력 취소 후 열·포트 대응으로 복귀"
        }
        else
        {
            "입력 취소"
        };
        div().id(visit.id()).flex().flex_wrap().gap_2().anchor_scroll(Some(self.actions_anchor.clone()))
            .when(self.is_import(), |actions| actions.pt_1())
            .child(visit.bind(control("measurement-review", review, 90).track_focus(&self.review_focus), cx, review_click))
            .when(self.review.as_ref().is_some_and(|review| review.candidate["can_apply"] == true), |actions|
            {
                let label = if self.is_import()
                {
                    "검토한 자료와 기록 함께 적용"
                }
                else
                {
                    "검토한 기록 적용"
                };
                actions.child(visit.bind(control("measurement-apply", label, 91)
                    .track_focus(&self.apply_focus).bg(rgb(0xe5eefc)), cx, apply_click))
            })
            .child(visit.bind(control("measurement-edit-cancel", cancel_label, 92), cx, cancel))
    }
}

impl ActionVisit
{
    /// @brief 검토가 무효가 되는 즉시 이전 접근성 요소와 새 요소를 분리한다.
    pub(super) fn id(self) -> String
    {
        format!("measurement-edit-actions-{}-{}-{}", self.page, self.review.unwrap_or(self.command), self.has_review)
    }

    /// @brief 마우스와 접근성 호출 모두 현재 보이는 측정 편집기의 같은 검토 회차에서만 실행한다.
    pub(super) fn bind(
        self, button: Stateful<Div>, cx: &mut Context<Workspace>,
        invoke: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    ) -> Stateful<Div>
    {
        trigger(button, cx, move |workspace, window, cx|
        {
            if let Some((view, _)) = workspace.visible_results()
                && view.tab == Tab::Measurement
                && let Some(draft) = &view.measurement.editor
                && draft.action_visit() == self
                && draft.review_focus.is_rendered(window)
            {
                invoke(workspace, window, cx);
            }
        })
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 같은 원문은 유지하고 표기 정밀도 변경과 조합 중인 입력은 다시 검토한다.
    #[test]
    fn preserves_only_the_exact_reviewed_text()
    {
        let input = json!({"specimen": "합성 시료", "start": {"text": "925.00", "unit": "MHz"}});
        let review = Review {input: input.clone(), candidate: Value::Null};
        assert!(!needs_review(&review, Some(&input)));
        let mut edited = input.clone();
        edited["start"]["text"] = json!("925");
        assert!(needs_review(&review, Some(&edited)));
        assert!(needs_review(&review, None));
        assert_eq!(review.input, input);
    }

    /// @brief 같은 초안에서 처음 입력, 검토, 수정, 재검토 및 검토 오류를 구별한다.
    #[test]
    fn expires_actions_on_each_review_and_edit()
    {
        let initial = ActionVisit {command: Uuid::new_v4(), page: Uuid::new_v4(), review: None, has_review: false};
        let reviewed = ActionVisit {review: Some(Uuid::new_v4()), has_review: true, ..initial};
        let edited = ActionVisit {has_review: false, ..reviewed};
        let repeated = ActionVisit {review: Some(Uuid::new_v4()), ..reviewed};
        let failed = ActionVisit {review: Some(Uuid::new_v4()), ..edited};
        let reopened = ActionVisit {page: Uuid::new_v4(), ..reviewed};
        let ids = [initial, reviewed, edited, repeated, failed, reopened].map(ActionVisit::id);
        assert_eq!(std::collections::HashSet::from(ids).len(), 6);
    }

    /// @brief 같은 자료와 포트를 유지해도 교정면을 바꾸면 이전 등록 후보를 쓸 수 없다.
    #[test]
    fn changing_only_the_imported_calibration_plane_requires_another_review()
    {
        let plane = "calibration.reference_planes";
        let input = json!({"operation":"import_record","parameters":{"changes":{"values":{
            (plane):{"value":[{"port_id":Uuid::from_u128(110),"reference_plane":"동축 지그에서 2 mm"}]}
        }}}});
        let review = Review { input: input.clone(), candidate: json!({"can_apply":true}) };
        let mut updated = input.clone();
        updated["parameters"]["changes"]["values"][plane]["value"][0]["reference_plane"] = json!("시료 접점에서 1 mm");
        assert!(needs_review(&review, Some(&updated)));
        assert!(!needs_review(&review, Some(&input)));
        let checked = Review { input: updated.clone(), candidate: json!({"can_apply":true}) };
        assert!(!needs_review(&checked, Some(&updated)));
        assert!(needs_review(&checked, Some(&input)));
    }
}
