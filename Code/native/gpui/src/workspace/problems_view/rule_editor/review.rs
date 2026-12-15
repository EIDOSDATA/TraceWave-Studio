//! @brief 문제표와 설계 규칙 검사표의 입력을 비교하고 검토한 편집기로만 결정을 전달한다.

use super::{Context, Error, FocusHandle, Pane, Rc, RuleEditor, Session, Uuid, Window, Workspace};
use crate::workspace::input_review::{Comparison, DesignDraft, Editor, Owner, changed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field
{
    Quantity,
    Reason,
    Save,
}

/// @brief 표시 단위와 수치 표기, 사유의 공백을 유지하며 실제로 바뀐 항목만 표시한다.
fn comparisons(title: &str, initial: &str, status: &str, value: &str, reason: &str) -> Vec<Comparison>
{
    let mut rows = Vec::new();
    if let Some(mut row) = changed(title, initial, value)
    {
        if initial.is_empty()
        {
            row.1 = status.to_owned();
        }
        rows.push(row);
    }
    if let Some(row) = changed("변경 사유", "", reason)
    {
        rows.push(row);
    }
    rows
}

/// @brief 적용 후에는 저장만 허용하며 조합 중인 칸, 거절된 입력, 첫 변경 순으로 초점을 정한다.
fn destination(applied: bool, composing: Option<Field>, quantity_changed: bool, reason: &str, rejected: Option<Field>) -> Field
{
    if applied
    {
        return Field::Save;
    }
    if let Some(field) = composing
    {
        return field;
    }
    if let Some(field) = rejected
    {
        return field;
    }
    if !quantity_changed && !reason.is_empty()
    {
        return Field::Reason;
    }
    Field::Quantity
}

impl RuleEditor
{
    /// @brief 확인 전에 발행한 단추만 폐기하고 입력과 코어 명령 번호는 보존한다.
    pub(in crate::workspace) fn renew_controls(&mut self)
    {
        self.controls = Uuid::new_v4();
        self.session = Rc::new(Session { command: self.session.command, applied: self.session.applied });
    }

    /// @brief 수량과 사유 중 어느 쪽의 한글 조합도 이탈 중에 확정하거나 버리지 않는다.
    fn composing(&self, cx: &Context<Workspace>) -> Option<Field>
    {
        if self.value.read(cx).committed_value().is_none()
        {
            return Some(Field::Quantity);
        }
        if self.reason.read(cx).committed_value().is_none()
        {
            return Some(Field::Reason);
        }
        None
    }

    /// @brief 입력 원문을 읽은 편집기의 초점을 변경표와 저장 오류에서 함께 사용한다.
    fn return_focus(&self, cx: &Context<Workspace>) -> FocusHandle
    {
        let rejected = self.rejected.then(||
        {
            if self.value_issue(cx).is_none() && self.reason_issue(cx).is_some()
            {
                return Field::Reason;
            }
            Field::Quantity
        });
        let field = destination(self.session.applied.is_some(), self.composing(cx),
            self.value.read(cx).value() != self.initial, self.reason.read(cx).value(), rejected);
        match field
        {
            Field::Quantity => self.value.read(cx).focus.clone(),
            Field::Reason => self.reason.read(cx).focus.clone(),
            Field::Save => self.save_focus.clone(),
        }
    }

    /// @brief 값과 사유를 계속 편집하거나 이미 적용한 같은 개정의 저장을 다시 시도한다.
    pub(in crate::workspace) fn focus_error(&mut self, error: &Error, window: &mut Window,
        cx: &mut Context<Workspace>) -> Option<String>
    {
        self.rejected = true;
        self.return_focus(cx).focus(window, cx);
        if self.composing(cx).is_none()
        {
            if self.value_issue(cx).is_some()
            {
                self.value.update(cx, |note, cx| note.select_for_correction(window, cx));
                return None;
            }
            if self.reason_issue(cx).is_some()
            {
                return None;
            }
        }
        Some(crate::core_display::error(error))
    }

    /// @brief 저장 단계의 오류에도 적용된 개정을 명시한다.
    pub(in crate::workspace) fn review_error(&self, error: Option<&str>, cx: &Context<Workspace>) -> String
    {
        let correction = self.correction(cx);
        let message = error.or(correction.as_deref()).unwrap_or("규칙 한계 입력을 확인하십시오.");
        match self.session.applied
        {
            Some(revision) => format!("적용 개정 {revision} · {message}"),
            None => message.to_owned(),
        }
    }

    /// @brief 같은 개정의 여러 한계는 편집 시작 때 고정한 명령으로 구분한다.
    fn review_input(&self, cx: &Context<Workspace>) -> Option<DesignDraft>
    {
        let comparisons = comparisons(&self.title, &self.initial, self.status,
            self.value.read(cx).value(), self.reason.read(cx).value());
        let composing = self.composing(cx).is_some();
        if comparisons.is_empty() && !composing && self.session.applied.is_none()
        {
            return None;
        }
        let title = match self.session.applied
        {
            Some(revision) => format!("{} · 적용 개정 {revision}", self.title),
            None => format!("검사 한계 · {}", self.title),
        };
        Some(DesignDraft
        {
            owner: Owner
            {
                editor: Editor::RuleQuantity,
                object: self.revision,
                command: self.session.command,
                revision: self.revision,
            },
            title,
            comparisons,
            focus: self.return_focus(cx),
            composing,
            applied: self.session.applied.is_some(),
        })
    }
}

impl Workspace
{
    /// @brief 가려진 다른 검사표의 수량이나 사유를 검토에 섞지 않는다.
    pub(in crate::workspace) fn rule_quantity_review(&self, cx: &Context<Self>) -> Option<DesignDraft>
    {
        let editor = match self.pane
        {
            Pane::Problems => self.problems.as_ref()?.rule_editor.as_ref()?,
            Pane::TargetBand => self.rule_results.as_ref()?.quantity_editor()?,
            _ => return None,
        };
        editor.review_input(cx)
    }

    /// @brief 확인에서 복귀할 때에는 표시 중인 편집기의 단추와 접근성 입력만 다시 연결한다.
    pub(in crate::workspace) fn renew_rule_controls(&mut self)
    {
        if self.pane == Pane::Problems && let Some(editor) = self.problems.as_mut().and_then(|view| view.rule_editor.as_mut())
        {
            editor.renew_controls();
        }
        else if self.pane == Pane::TargetBand && let Some(results) = &mut self.rule_results
        {
            results.renew_quantity_controls();
        }
    }

    /// @brief 조합이 끝나지 않은 입력은 원래 편집기에서 안내한다.
    pub(in crate::workspace) fn show_rule_quantity_error(&mut self, message: String)
    {
        if self.pane == Pane::TargetBand && let Some(results) = &mut self.rule_results
        {
            results.show_quantity_error(message);
        }
        else
        {
            self.error = Some(message);
        }
    }

    /// @brief 이미 확인한 결정은 다시 묻지 않고 해당 표의 원래 저장 또는 복귀 경로로 전달한다.
    pub(in crate::workspace) fn resolve_rule_quantity(&mut self, apply: bool, window: &mut Window,
        cx: &mut Context<Self>) -> Result<(), String>
    {
        if self.pane == Pane::TargetBand
        {
            return self.resolve_result_quantity(apply, window, cx);
        }
        if apply
        {
            self.save_problem_rule(window, cx);
        }
        else
        {
            self.close_problem_rule(window, cx);
        }
        if let Some(editor) = self.problems.as_ref().and_then(|view| view.rule_editor.as_ref())
        {
            return Err(editor.review_error(self.error.as_deref(), cx));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 기판 폭 15 mm에서 입력한 소수 표기와 변경 사유를 한계 단위와 함께 보존한다.
    #[test]
    fn board_width_preserves_text_and_returns_to_the_quantity()
    {
        let title = "기판 X 최대 크기 (mm)";
        let status = "저장된 한계 값";
        assert!(comparisons(title, "15", status, "15", "").is_empty());
        let rows = comparisons(title, "15", status, "14.00", " 외함 치수 ");
        assert_eq!(rows, vec![
            (title.to_owned(), "15".to_owned(), "14.00".to_owned()),
            ("변경 사유".to_owned(), String::new(), " 외함 치수 ".to_owned()),
        ]);
        assert_eq!(destination(false, None, true, " 외함 치수 ", None), Field::Quantity);
        assert_eq!(destination(false, None, true, "", Some(Field::Reason)), Field::Reason);
        assert_eq!(destination(true, None, true, " 외함 치수 ", Some(Field::Quantity)), Field::Save);
    }

    /// @brief 잘못된 간격을 먼저 선택하고 교정한 뒤 사유의 길이와 공백을 확인한다.
    #[test]
    fn rejected_spacing_preserves_the_entered_zero_and_reason()
    {
        let reason = "층".repeat(513);
        assert_eq!(destination(false, None, true, &reason, Some(Field::Quantity)), Field::Quantity);
        assert_eq!(destination(false, None, true, &reason, Some(Field::Reason)), Field::Reason);
        assert_eq!(destination(false, Some(Field::Reason), true, "", Some(Field::Quantity)), Field::Reason);
        let rows = comparisons("최소 간격 (um)", "250", "저장된 한계 값", "0.00", " 위치 확인 ");
        assert_eq!((rows[0].1.as_str(), rows[0].2.as_str()), ("250", "0.00"));
        assert_eq!(rows[1].2, " 위치 확인 ");
    }

    /// @brief 사유만 입력한 경우와 미정 수량을 구별하고 조합 중에는 해당 입력으로 복귀한다.
    #[test]
    fn reason_only_and_composition_keep_their_own_focus()
    {
        let rows = comparisons("최소 간격 (mm)", "2.5", "저장된 한계 값", "2.5", "간격 확인");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "변경 사유");
        assert_eq!(destination(false, None, false, "간격 확인", None), Field::Reason);
        for field in [Field::Quantity, Field::Reason]
        {
            assert_eq!(destination(false, Some(field), true, "수정", None), field);
        }
        let rows = comparisons("최소 간격 (mm)", "", "저장된 한계 미정", "0", "");
        assert_eq!(rows[0].1, "저장된 한계 미정");
        assert_eq!(rows[0].2, "0");
    }
}
