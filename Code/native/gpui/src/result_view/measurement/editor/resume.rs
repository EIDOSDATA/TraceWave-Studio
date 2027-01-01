//! @brief 측정 자료 가져오기와 기록 검토를 오갈 때 편집 중인 원문과 돌아갈 위치를 표시한다.

use super::super::navigation::trigger;
use super::{Draft, MeasurementView, Review, Tab, Workspace, control, resume_import, status};
use gpui::{Context, Div, FocusHandle, Window, div, prelude::*, rgb};
use uuid::Uuid;

/// @brief 제목과 동작은 실제 복귀 지점과 일치해야 한다. 등록은 검토표에서 별도로 실행한다.
fn destination(review: Option<&Review>, recheck: bool) -> (&'static str, &'static str)
{
    if review.is_some_and(|value| value.candidate["can_apply"] == true)
    {
        return ("검토 완료 · 등록 전", "가져오기 검토표로 돌아가기");
    }
    if recheck || review.is_some()
    {
        return ("재검토 필요 · 등록 보류", "시료와 교정 입력으로 돌아가기");
    }
    ("기록 입력 중 · 등록 전", "시료와 교정 입력으로 돌아가기")
}

impl MeasurementView
{
    /// @brief 다른 화면을 거쳐 같은 검토표로 돌아온 경우에도 이전 접근성 명령을 만료한다.
    pub(in crate::result_view) fn prepare_record_visit(&mut self, tab: Tab, window: &Window)
    {
        let Some(draft) = &mut self.editor else
        {
            return;
        };
        let handle = match tab
        {
            Tab::Import if draft.is_import() => draft.resume_focus.handle(),
            Tab::Measurement => draft.review_focus.clone(),
            _ => return,
        };
        if !handle.is_rendered(window)
        {
            draft.page_id = Uuid::new_v4();
        }
    }

    /// @brief 가져오기 탭의 첫 키보드 이동 대상은 열려 있는 기록의 복귀 단추다.
    pub(in crate::result_view) fn resume_handle(&self) -> Option<FocusHandle>
    {
        self.editor.as_ref().filter(|draft| draft.is_import()).map(|draft| draft.resume_focus.handle())
    }

    /// @brief 현재 선택된 다른 결과와 구분하여 편집을 시작한 원문과 미등록 상태를 보여 준다.
    pub(in crate::result_view) fn resume_panel(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let draft = self.editor.as_ref()?;
        let (file, _) = draft.import.as_ref()?.description();
        Some(draft.resume_controls(file, cx))
    }
}

impl Draft
{
    /// @brief 복귀 요청은 현재 창에 보이는 같은 초안에서만 받는다.
    fn resume_controls(&self, file: String, cx: &mut Context<Workspace>) -> Div
    {
        let visit = self.action_visit();
        let (state, label) = destination(self.review.as_ref(), self.needs_recheck());
        let button = control("measurement-import-resume", label, 45).track_focus(&self.resume_focus.handle());
        let resume = trigger(button, cx, move |workspace, window, cx|
        {
            if let Some((view, _)) = workspace.visible_results()
                && view.tab == Tab::Import
                && let Some(draft) = &view.measurement.editor
                && draft.is_import()
                && draft.action_visit() == visit
                && draft.resume_focus.handle().is_rendered(window)
            {
                resume_import(workspace, window, cx);
            }
        });
        // 교정 입력의 스크롤 위치를 이어받지 않고 상태와 파일명을 복귀 단추와 함께 드러낸다.
        self.resume_focus.track_trailing_preview(div().min_w_0().flex().flex_col().gap_2()
            .child(status("measurement-resume-state", state.to_owned())
                .p_2().bg(rgb(0xe7f1ff)).text_color(rgb(0x174982)))
            .child(status("measurement-resume-file", file))
            .child(div().id(format!("resume-{}", visit.id())).flex().flex_wrap().child(resume)))
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::{Value, json};

    /// @brief 입력 중이거나 오류가 남은 후보는 등록 단계로 안내하지 않는다.
    #[test]
    fn unfinished_inputs_return_to_the_editor()
    {
        let invalid = Review {input: Value::Null, candidate: json!({"can_apply": false})};
        assert_eq!(destination(None, false).0, "기록 입력 중 · 등록 전");
        assert_eq!(destination(None, true), destination(Some(&invalid), false));
        assert_eq!(destination(Some(&invalid), false).1, "시료와 교정 입력으로 돌아가기");
    }

    /// @brief 유효한 검토는 미등록 상태와 검토표 복귀를 함께 안내한다.
    #[test]
    fn reviewed_record_returns_before_registration()
    {
        let valid = Review {input: Value::Null, candidate: json!({"can_apply": true})};
        assert_eq!(destination(Some(&valid), false), ("검토 완료 · 등록 전", "가져오기 검토표로 돌아가기"));
    }

    /// @brief 교정 입력 수정 뒤에는 재검토할 원문으로, 재검토 뒤에는 미등록 검토표로 복귀한다.
    #[test]
    fn corrected_import_resumes_at_the_editor_until_checked()
    {
        let pending = ("재검토 필요 · 등록 보류", "시료와 교정 입력으로 돌아가기");
        let ready = ("검토 완료 · 등록 전", "가져오기 검토표로 돌아가기");
        let review = |valid| Review {input: Value::Null, candidate: json!({"can_apply":valid})};
        assert_eq!(destination(Some(&review(true)), false), ready);
        assert_eq!(destination(None, true), pending);
        assert_eq!(destination(Some(&review(false)), false), pending);
        assert_eq!(destination(Some(&review(true)), false), ready);
    }
}
