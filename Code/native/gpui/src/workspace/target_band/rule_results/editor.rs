//! @brief 검사 결과에서 연 입력의 편집과 취소·저장 후 복귀를 담당한다.

use super::{Context, Error, Input, LinkedForm, Result, RuleEditor, RuleResults, Uuid, Window, Workspace};
use crate::workspace::TargetDeparture;

impl RuleResults
{
    /// @brief 검사 결과표에서 실제로 열어 둔 규칙 편집기만 이탈 확인 대상으로 삼는다.
    pub(in crate::workspace) fn quantity_editor(&self) -> Option<&RuleEditor>
    {
        self.editor.as_ref().filter(|_| self.open)
    }

    /// @brief 확인창을 닫아 돌아와도 직전 입력 화면에서 받은 요청을 실행하지 않는다.
    pub(in crate::workspace) fn renew_quantity_controls(&mut self)
    {
        if self.open && let Some(editor) = &mut self.editor
        {
            editor.renew_controls();
        }
    }

    /// @brief 조합 중인 수량과 사유의 오류를 검사 결과표 안에서 표시한다.
    pub(in crate::workspace) fn show_quantity_error(&mut self, message: String)
    {
        self.error = Some(message);
    }
}

impl Workspace
{
    /// @brief 현재 선택의 편집 종류에 해당하는 입력만 연다.
    pub(super) fn open_rule_result_input(&mut self, revision: Uuid, input: Input, window: &mut Window, cx: &mut Context<Self>)
    {
        let opened = self.prepare_rule_result_input(revision, input, window, cx);
        if let Some(results) = &mut self.rule_results
        {
            match opened
            {
                Ok(form) =>
                {
                    results.error = None;
                    results.renew_page();
                    results.linked_form = form;
                    results.open = form.is_none();
                }
                Err(error) => results.error = Some(error.to_string()),
            }
            cx.notify();
        }
    }

    /// @brief 현재 저장한 개정의 입력인지 확인한 뒤 편집기를 열고 초점을 이동한다.
    fn prepare_rule_result_input(&mut self, revision: Uuid, input: Input, window: &mut Window, cx: &mut Context<Self>)
        -> Result<Option<LinkedForm>>
    {
        if self.project.head() != revision || self.project.saved_revision() != revision
        {
            return Err(Error::Conflict("현재 저장 개정을 다시 검사한 뒤 관련 입력을 여십시오."));
        }
        match input
        {
            Input::Quantity(input) =>
            {
                let fields = self.project.desktop_rule_quantity_fields(revision, input)?;
                let editor = RuleEditor::new(revision, input, &fields, cx)?.in_rule_results(window, cx);
                if let Some(results) = &mut self.rule_results
                {
                    editor.focus(window, cx);
                    results.editor = Some(editor);
                    self.scroll.set_offset(Default::default());
                }
                Ok(None)
            }
            Input::Parameter { target, parameter, field } =>
            {
                self.open_parameter_from_rule_results(revision, target, parameter, field, window, cx)?;
                Ok(Some(LinkedForm::Parameter))
            }
            Input::Connection(id) =>
            {
                self.open_connection_from_rule_results(revision, id, window, cx)?;
                Ok(Some(LinkedForm::Connection))
            }
        }
    }

    /// @brief 검사 결과에서 진입한 연결 폼을 판별한다.
    pub(in crate::workspace::target_band) fn rule_results_linked_to(&self, form: LinkedForm) -> bool
    {
        self.rule_results.as_ref().is_some_and(|results| results.linked_form == Some(form))
    }

    /// @brief 입력을 닫으면 검사 범위와 선택된 검사 행을 복원한다.
    pub(in crate::workspace::target_band) fn return_to_rule_results(&mut self, form: LinkedForm, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        let Some(results) = self.rule_results.as_mut().filter(|results| results.linked_form == Some(form)) else
        {
            return false;
        };
        results.open = true;
        results.linked_form = None;
        results.error = None;
        results.copied = None;
        if form == LinkedForm::Parameter && !results.from_constraints
        {
            if let Some(band) = &mut self.target_band
            {
                band.constraints = None;
            }
        }
        self.scroll.set_offset(Default::default());
        results.table.focus_after_layout(&self.scroll, window, cx);
        cx.notify();
        true
    }

    /// @brief 저장이 실패하면 사유와 편집값을 유지한다.
    pub(super) fn save_rule_result_input(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(mut editor) = self.rule_results.as_mut().and_then(|results| results.editor.take()) else
        {
            return;
        };
        match editor.save(self, cx)
        {
            Ok(()) => self.finish_rule_result_input(window, cx),
            Err(error) =>
            {
                let message = editor.focus_error(&error, window, cx);
                editor.reveal_result_error(&self.scroll);
                if let Some(results) = &mut self.rule_results
                {
                    results.editor = Some(editor);
                    results.error = message;
                    cx.notify();
                }
            }
        }
    }

    /// @brief 수정한 입력을 취소하면 기존 이탈 확인을 거치고 그대로인 수량은 즉시 닫는다.
    pub(super) fn close_rule_result_input(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.request_target_departure(TargetDeparture::Dismiss, window, cx)
        {
            self.finish_rule_result_input(window, cx);
        }
    }

    /// @brief 확인한 입력만 적용하거나 버리고 저장 실패 시 같은 편집기와 오류를 유지한다.
    pub(in crate::workspace) fn resolve_result_quantity(&mut self, apply: bool, window: &mut Window,
        cx: &mut Context<Self>) -> std::result::Result<(), String>
    {
        if apply
        {
            self.save_rule_result_input(window, cx);
        }
        else
        {
            self.finish_rule_result_input(window, cx);
        }
        if let Some(results) = &self.rule_results && let Some(editor) = results.quantity_editor()
        {
            return Err(editor.review_error(results.error.as_deref(), cx));
        }
        Ok(())
    }

    /// @brief 이전 검사 결과와 선택 행을 보존하고 원래 표로 복귀한다.
    fn finish_rule_result_input(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(results) = &mut self.rule_results
        {
            results.editor = None;
            results.error = None;
            results.copied = None;
            results.table.focus_after_layout(&self.scroll, window, cx);
            cx.notify();
        }
    }
}
