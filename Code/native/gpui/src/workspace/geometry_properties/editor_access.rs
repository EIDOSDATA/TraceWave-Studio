//! @brief 도체 속성의 입력과 실행 명령을 현재 편집 화면 및 적용 개정에 한정한다.

use super::{Context, Div, GeometryProperties, Pane, Uuid, Window, Workspace, control, div};
use gpui::{AccessibleAction, KeyDownEvent, Stateful, prelude::*};
use std::rc::Rc;

/// @brief 코어의 편집 명령과 별도로 속성 화면이 다시 열릴 때마다 접근성 요소를 구분한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Controls
{
    generation: Uuid,
    revision: Uuid,
}

impl Controls
{
    /// @brief 적용 전에는 편집 기준 개정, 적용 후에는 영수증의 개정에 연결한다.
    pub(super) fn new(revision: Uuid) -> Self
    {
        Self { generation: Uuid::new_v4(), revision }
    }

    /// @brief 출처나 이탈 확인에서 돌아오면 개정을 유지하면서 이전 조작만 만료시킨다.
    fn renewed(self) -> Self
    {
        Self::new(self.revision)
    }

    /// @brief 기존 입력란의 공개 이름과 초점은 그대로 두고 내부 경로만 바꾼다.
    pub(super) fn id(self) -> String
    {
        format!("geometry-properties-{}", self.generation)
    }

    /// @brief 저장 재시도는 처음 적용된 개정에만 허용한다.
    pub(super) fn matches_revision(self, revision: Uuid) -> bool
    {
        self.revision == revision
    }

    /// @brief 다른 도체를 열거나 같은 속성에서 출처로 이동한 뒤의 요청을 거절한다.
    fn active(self, workspace: &Workspace, window: &mut Window) -> bool
    {
        workspace.pane == Pane::Design && !workspace.has_input_review()
            && workspace.geometry_properties.as_ref().is_some_and(|editor|
            {
                editor.controls == self && editor.source.is_none() && editor.apply_focus.handle().is_rendered(window)
            })
    }

    /// @brief 조합 중인 Esc와 출처에서 돌아올 때 눌린 채로 남은 키는 속성 취소로 처리하지 않는다.
    pub(super) fn key_down(self, workspace: &mut Workspace, event: &KeyDownEvent,
        window: &mut Window, cx: &mut Context<Workspace>)
    {
        if event.keystroke.key != "escape" || event.keystroke.modifiers.modified() || event.is_held
            || !self.active(workspace, window)
        {
            return;
        }
        if workspace.geometry_properties.as_ref().is_some_and(|editor| editor.composing(cx))
        {
            return;
        }
        workspace.cancel_geometry_properties(window, cx);
        cx.stop_propagation();
    }

    /// @brief 포인터와 Windows 접근성 실행이 같은 편집기 확인을 거치도록 한다.
    fn bind(self, button: Stateful<Div>, cx: &mut Context<Workspace>,
        run: fn(&mut Workspace, &mut Window, &mut Context<Workspace>)) -> Stateful<Div>
    {
        let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
        {
            if self.active(workspace, window)
            {
                run(workspace, window, cx);
            }
        }));
        let click = activate.clone();
        button.on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
    }
}

impl GeometryProperties
{
    /// @brief 출처와 이탈 확인을 왕복해도 사용자 원문·초점·편집 명령·적용 개정은 유지한다.
    pub(in crate::workspace) fn renew_editor_controls(&mut self)
    {
        self.controls = self.controls.renewed();
    }

    /// @brief 조합 중인 입력란을 출처 화면 뒤에 숨기지 않는다.
    fn composing(&self, cx: &Context<Workspace>) -> bool
    {
        self.fields.iter().any(|field| field.note.read(cx).committed_value().is_none())
    }

    /// @brief 기존 탭 순서대로 적용·취소·출처를 제공하고 미저장 상태에서는 취소를 숨긴다.
    pub(super) fn editor_actions(&self, cx: &mut Context<Workspace>) -> Div
    {
        let title = self.stage.action();
        let apply = control("apply-geometry-properties", title, 66);
        div().flex().flex_wrap().gap_2()
            .child(self.apply_focus.track(self.controls.bind(apply, cx, Workspace::save_geometry_properties)))
            .when(!self.stage.applied(), |actions|
            {
                let cancel = control("cancel-geometry-properties", "취소", 67);
                actions.child(self.cancel_focus.track(self.controls.bind(cancel, cx, Workspace::cancel_geometry_properties)))
            })
            .when(!self.from_problem, |actions|
            {
                let source = control("geometry-open-source", "출처와 채택 이력", 68);
                actions.child(self.source_entry.track(self.controls.bind(source, cx, Workspace::enter_property_source)))
            })
    }
}

impl Workspace
{
    /// @brief 해당 속성의 개정에서만 출처를 열고 조합이 남아 있으면 입력을 유지한다.
    fn enter_property_source(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &self.geometry_properties else
        {
            return;
        };
        if !editor.controls.matches_revision(self.project.head())
        {
            self.error = Some("도체의 편집 개정이 달라졌습니다. 현재 속성을 다시 확인하십시오.".to_owned());
            cx.notify();
            return;
        }
        if editor.composing(cx)
        {
            self.error = Some("한글 조합을 확정하거나 취소한 뒤 출처를 여십시오.".to_owned());
            cx.notify();
            return;
        }
        self.open_geometry_source(window, cx);
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 같은 개정의 다른 도체나 같은 도체의 재진입도 이전 자동화 경로를 재사용하지 않는다.
    #[test]
    fn reopening_properties_expires_the_previous_controls()
    {
        let initial = Controls::new(Uuid::from_u128(1));
        let second = Controls::new(initial.revision);
        let reopened = initial.renewed();
        assert_ne!(initial.id(), second.id());
        assert_ne!(initial, reopened);
        assert_ne!(initial.id(), reopened.id());
        assert!(reopened.matches_revision(initial.revision));
    }

    /// @brief 적용 후 출처를 왕복해도 저장은 같은 영수증의 개정에만 남는다.
    #[test]
    fn retry_keeps_the_applied_revision_and_expires_draft_actions()
    {
        let draft = Controls::new(Uuid::from_u128(1));
        let applied = Controls::new(Uuid::from_u128(2));
        let retry = applied.renewed();
        assert_ne!(draft.id(), applied.id());
        assert_ne!(applied.id(), retry.id());
        assert!(retry.matches_revision(applied.revision));
        assert!(!retry.matches_revision(draft.revision));
        assert!(!retry.matches_revision(Uuid::from_u128(3)));
    }
}
