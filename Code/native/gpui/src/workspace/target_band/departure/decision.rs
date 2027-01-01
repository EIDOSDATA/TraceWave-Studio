//! @brief 확인이 열린 편집기에만 변경을 전달하며 오류와 응답 재시도 중 입력을 보호한다.

use super::*;
use crate::workspace::input_review::save_advice;

/// @brief 화면을 닫기 전에 선택할 수 있는 세 가지 동작을 구분한다.
#[derive(Clone, Copy)]
pub(super) enum Decision
{
    Stay,
    Discard,
    Apply,
}

impl Workspace
{
    /// @brief 이전 확인 카드의 지연 명령은 지금 표시된 다른 입력에 적용하지 않는다.
    pub(super) fn decide_input(
        &mut self, token: Uuid, decision: Decision, window: &mut Window, cx: &mut Context<Self>,
    )
    {
        if !self.target_departure.as_ref().is_some_and(|pending| pending.token == token)
        {
            return;
        }
        match decision
        {
            Decision::Stay => self.keep_editing(window, cx),
            Decision::Discard => self.resolve_departure(false, window, cx),
            Decision::Apply => self.resolve_departure(true, window, cx),
        }
    }

    /// @brief 적용된 개정은 저장 단추로, 미적용 초안은 실제 변경한 입력으로 복귀한다.
    fn keep_editing(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(pending) = self.target_departure.take() else
        {
            return;
        };
        self.scroll.set_offset(pending.offset);
        if pending.applied_revision.is_some()
        {
            if pending.editor_applied && pending.owner.is_none()
            {
                pending.return_focus.focus(window, cx);
            }
            else if self.pane == Pane::Design && let Some(focus) = &self.board_save_focus
            {
                focus.focus(window, cx);
            }
            else if let Some(focus) = &self.save_revision_focus
            {
                focus.focus(window, cx);
            }
        }
        else
        {
            if self.pane == Pane::Design && pending.owner.is_some()
            {
                self.compact_design.show_properties();
            }
            pending.return_focus.focus(window, cx);
        }
        cx.notify();
    }

    /// @brief 입력 검증에 실패해도 캡처한 비교표와 원래 이동 목적지를 유지한다.
    fn resolve_departure(&mut self, apply: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(mut pending) = self.target_departure.take() else
        {
            return;
        };
        if !apply && !pending.can_discard()
        {
            self.target_departure = Some(pending);
            return;
        }
        if let Some(revision) = pending.applied_revision
        {
            if revision != self.project.head()
            {
                pending.save_advice = None;
                self.review_error(pending, "현재 개정이 달라졌습니다. 프로젝트로 돌아가 변경 내용을 다시 확인하십시오.".to_owned(), window, cx);
                return;
            }
        }
        else
        {
            let result = if let Some(owner) = pending.owner
            {
                self.resolve_design_review(owner, &pending.comparisons, apply, window, cx)
            }
            else if apply
            {
                if let Some(focus) = self.apply_target_band_edit(window, cx)
                {
                    pending.return_focus = focus;
                }
                if let Some(band) = &self.target_band && let Some(draft) = &band.draft
                {
                    Err(band.edit_error.clone().or_else(|| draft.criterion_error(cx))
                        .unwrap_or_else(|| "목표 입력을 확인하십시오.".to_owned()))
                }
                else
                {
                    Ok(())
                }
            }
            else
            {
                self.discard_target_band_edit(window, cx);
                Ok(())
            };
            if let Err(error) = result
            {
                if let Some(owner) = pending.owner && let Some(active) = self.design_review(cx)
                    && active.owner == owner
                {
                    pending.editor_applied = active.applied;
                    pending.return_focus = active.focus;
                }
                self.review_error(pending, error, window, cx);
                return;
            }
            pending.applied_revision = apply.then(|| self.project.head());
            if apply && pending.owner.is_none() && pending.removal.is_none()
            {
                pending.object_id = self.target_band.as_ref().and_then(|band| band.pending_selection);
            }
        }
        if !apply && pending.action.saves_before_leaving()
            && self.project.head() != self.project.saved_revision()
            && self.request_target_departure(pending.action, window, cx)
        {
            return;
        }
        if apply && pending.action.saves_before_leaving() && !pending.editor_saves()
            && let Err(error) = self.finish_edit()
        {
            let saved = pending.applied_revision == Some(self.project.saved_revision());
            pending.save_advice = save_advice(&error, saved);
            self.review_error(pending, error.to_string(), window, cx);
            return;
        }
        match pending.action
        {
            TargetDeparture::Dismiss => {}
            TargetDeparture::Navigate(pane) => self.navigate_main(pane, window, cx),
            TargetDeparture::ExpandDock(dock) => self.expand_job_dock(dock, window, cx),
            TargetDeparture::SelectDockJob(id) => self.expand_dock_job(id, window, cx),
            TargetDeparture::Literature => self.open_literature(window, cx),
            TargetDeparture::Matching => self.open_matching(window, cx),
            TargetDeparture::PcbImport => self.open_pcb_import(window, cx),
            TargetDeparture::OriginalProject =>
            {
                if !self.block_editor_exit(true, window, cx)
                {
                    self.return_to_original(window, cx);
                }
            }
            TargetDeparture::CloseWindow =>
            {
                if !self.block_editor_exit(false, window, cx) && self.stop_solver_for_close(cx)
                {
                    window.remove_window();
                }
            }
        }
        cx.notify();
    }

    /// @brief 오류에 대한 다음 동작은 계속 편집부터 제안하며 직전 명령을 자동으로 반복하지 않는다.
    fn review_error(
        &mut self, mut pending: PendingTargetInput, error: String, window: &mut Window, cx: &mut Context<Self>,
    )
    {
        pending.error = Some(error);
        pending.token = Uuid::new_v4();
        pending.body_scroll = ScrollHandle::new();
        pending.focus.focus(window, cx);
        self.target_departure = Some(pending);
        self.scroll.set_offset(Default::default());
        cx.notify();
    }
}
