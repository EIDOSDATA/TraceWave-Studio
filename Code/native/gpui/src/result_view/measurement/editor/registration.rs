//! @brief 원문과 기록을 함께 적용하기 전에 검토 표와 입력 복귀 경로를 분리한다.

use super::{Draft, ImportDraft, Review, Workspace, control, focus, reveal_focus, status};
use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, Window, div, prelude::*, rgb};

#[derive(Clone, Copy)]
enum Destination
{
    Specimen,
    Calibration,
    Apply,
}

impl Draft
{
    /// @brief 검토 화면을 닫으면 기존 입력을 유지하고 검토 해시만 사용하지 않게 한다.
    fn destination(&mut self, target: Destination, cx: &Context<Workspace>) -> Option<(FocusHandle, ScrollAnchor)>
    {
        if !self.is_import() || !self.review.as_ref().is_some_and(|review| review.candidate["can_apply"] == true)
        {
            return None;
        }
        let field = match target
        {
            Destination::Specimen => self.text_inputs.first()?,
            Destination::Calibration => self.text_inputs.get(4)?,
            Destination::Apply => return Some((self.apply_focus.clone(), self.actions_anchor.clone())),
        };
        let next = (field.handle(cx), field.anchor.clone());
        self.review = None;
        Some(next)
    }

    /// @brief 적용 단추로 바로 이동해도 등록은 별도 실행으로만 시작한다.
    pub(super) fn registration(&self, import: &ImportDraft, review: &Review, cx: &mut Context<Workspace>) -> Div
    {
        let candidate = &review.candidate;
        let name = candidate["record"]["name"].as_str().unwrap_or_default();
        let title = format!("측정 자료 가져오기 검토 · {name} · 등록 전");
        let visit = self.action_visit();
        let start = div().id(format!("summary-{}", visit.id())).accessibility_id("measurement-import-summary")
            .role(Role::Group).aria_label(title.clone()).track_focus(&self.registration_start.focus)
            .p_2().bg(rgb(0xe7f1ff))
            .focus(|style| style.bg(rgb(0xd3e6ff))).child(title);
        let mut actions = div().id(format!("registration-{}", visit.id())).flex().flex_wrap().gap_2();
        for (index, (target, id, label)) in [
            (Destination::Specimen, "measurement-import-edit-specimen", "시료 입력 수정"),
            (Destination::Calibration, "measurement-import-edit-calibration", "교정 입력 수정"),
            (Destination::Apply, "measurement-import-to-apply", "등록 동작으로 이동"),
        ].into_iter().enumerate()
        {
            actions = actions.child(visit.bind(control(id, label, 67 + index as isize), cx, move |workspace, window, cx|
            {
                jump(workspace, target, window, cx);
            }));
        }
        let total = candidate["descriptor"]["sample_count"].as_u64().unwrap_or_default();
        div().min_w_0().flex().flex_col().gap_2()
            // 배율에 따른 반올림에도 제목의 위쪽 경계까지 노출한다.
            .child(div().id("measurement-import-heading").pt_1()
                .anchor_scroll(Some(self.registration_start.anchor.clone())).child(start))
            .child(div().flex().flex_col()
                .child(status("measurement-import-reviewed",
                    format!("복소 자료 {total}개 표본과 측정 기록을 함께 등록합니다.")))
                .child(status("measurement-import-review-port-summary",
                    import.channel_ports(|id| self.calibration_ports.design_feed(id)))))
            .child(actions)
            .child(import.combined_review(candidate))
            .child(status("measurement-import-review-revision",
                format!("기준 편집 개정 {} · 등록 후 프로젝트를 저장하십시오.", self.revision)))
    }
}

/// @brief 최종 검토만 닫고 시료 또는 교정 입력의 실제 초점을 새 배치에서 다시 표시한다.
fn jump(workspace: &mut Workspace, target: Destination, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|result, _|
    {
        let draft = result.measurement.editor.as_mut()?;
        draft.destination(target, cx)
    }).flatten();
    if let Some((handle, anchor)) = next
    {
        reveal_focus(handle.clone(), anchor, window, cx);
        focus(Some(handle), window, cx);
    }
}
