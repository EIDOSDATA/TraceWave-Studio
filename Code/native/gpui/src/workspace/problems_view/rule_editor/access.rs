//! @brief 규칙 한계 입력과 저장 재시도의 명령 수명을 해당 편집기에 한정한다.

use super::{Context, Div, Pane, Rc, Uuid, Window, Workspace};
use gpui::{AccessibleAction, Stateful, prelude::*};

pub(super) type Action = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);

/// @brief 코어 명령 번호는 한 번만 발급하고 적용 후에는 실제 개정을 기억한다.
pub(super) struct Session
{
    pub(super) command: Uuid,
    pub(super) applied: Option<Uuid>,
}

impl Session
{
    /// @brief 같은 진단을 다시 열어도 이전 초안의 입력과 단추를 재사용하지 않는다.
    pub(super) fn draft() -> Rc<Self>
    {
        Rc::new(Self { command: Uuid::new_v4(), applied: None })
    }

    /// @brief 이전 초안의 약한 참조를 만료시키고 같은 명령의 저장 단계로 넘어간다.
    pub(super) fn after_apply(&self, revision: Uuid) -> Rc<Self>
    {
        Rc::new(Self { command: self.command, applied: Some(revision) })
    }

    /// @brief 하위 입력란과 단추의 공개 자동화 이름은 그대로 두고 AccessKit 노드만 구분한다.
    pub(super) fn element_id(&self) -> String
    {
        match self.applied
        {
            Some(revision) => format!("problem-rule-save-{}-{revision}", self.command),
            None => format!("problem-rule-draft-{}", self.command),
        }
    }
}

impl super::RuleEditor
{
    /// @brief 숨겨 둔 원본 사본의 편집기가 남아 있어도 현재 창에 표시된 편집기만 실행한다.
    pub(super) fn bind(&self, button: Stateful<Div>, pane: Pane, action: Action,
        cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let owner = Rc::downgrade(&self.session);
        let save_focus = self.save_focus.clone();
        let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
        {
            if workspace.pane != pane || workspace.has_input_review() || !save_focus.is_rendered(window)
            {
                return;
            }
            let Some(session) = owner.upgrade() else
            {
                return;
            };
            let visible = match pane
            {
                Pane::Problems => workspace.problems.as_ref().and_then(|view| view.rule_editor.as_ref())
                    .is_some_and(|editor| Rc::ptr_eq(&editor.session, &session)),
                Pane::TargetBand => workspace.rule_results.as_ref().is_some_and(|results| results.is_open()),
                _ => false,
            };
            if visible
            {
                action(workspace, window, cx);
            }
        }));
        let click = activate.clone();
        button.on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 같은 검사에서 다시 시작한 초안의 입력과 실행에 이전 접근성 노드를 연결하지 않는다.
    #[test]
    fn reopening_a_rule_expires_the_previous_draft()
    {
        let first = Session::draft();
        let stale = Rc::downgrade(&first);
        let original = first.element_id();
        assert_eq!(original, first.element_id());
        drop(first);
        let current = Session::draft();
        assert_ne!(original, current.element_id());
        assert!(stale.upgrade().is_none());
    }

    /// @brief 적용 뒤 저장이 실패해도 새 편집을 만들지 않고 이전 취소와 적용을 차단한다.
    #[test]
    fn retry_preserves_the_applied_revision_and_expires_the_edit_controls()
    {
        let mut active = Session::draft();
        let command = active.command;
        let original = active.element_id();
        let stale = Rc::downgrade(&active);
        let revision = Uuid::from_u128(54);
        active = active.after_apply(revision);
        assert!(stale.upgrade().is_none());
        assert_ne!(original, active.element_id());
        assert_eq!(active.command, command);
        assert_eq!(active.applied, Some(revision));
    }
}
