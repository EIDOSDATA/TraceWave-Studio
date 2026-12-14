//! @brief 검사 결과에서 연 입력의 편집과 취소·저장 후 복귀를 담당한다.

use super::{Context, Error, Input, LinkedForm, Result, RuleEditor, Uuid, Window, Workspace};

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
                let editor = RuleEditor::new(revision, input, &fields, cx)?;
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
        results.table.focus(window, cx);
        results.reveal(window, cx);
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
            Ok(()) => self.close_rule_result_input(window, cx),
            Err(error) =>
            {
                if let Some(results) = &mut self.rule_results
                {
                    results.editor = Some(editor);
                    results.error = Some(error.to_string());
                    cx.notify();
                }
            }
        }
    }

    /// @brief 취소하면 선택한 행에 복귀하고 저장한 뒤에는 이전 판정을 그대로 둔다.
    pub(super) fn close_rule_result_input(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(results) = &mut self.rule_results
        {
            results.editor = None;
            results.error = None;
            results.copied = None;
            results.table.focus(window, cx);
            results.reveal(window, cx);
            cx.notify();
        }
    }
}
