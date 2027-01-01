//! @brief 현재 후보의 검토 명령과 화면을 구분해 표시 중인 도체만 적용한다.

use super::{Workspace, linked_target};
use gpui::{Context, Div, Stateful, Window, prelude::*};
use serde_json::json;
use uuid::Uuid;

#[cfg(test)]
mod tests;

/// @brief 같은 검토에서 적용 전 기판을 왕복해도 지난 화면의 명령은 다시 쓰지 않는다.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::workspace::literature) struct Frame
{
    id: Uuid,
    before: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Action
{
    Compare,
    Edit,
    Refresh,
    Apply,
    Close,
}

/// @brief 도체를 적용할 명령 ID는 보기를 전환해도 유지한다.
#[derive(Clone, Copy)]
pub(super) struct Request
{
    pub(super) frame: Frame,
    pub(super) command: Uuid,
}

impl Frame
{
    /// @brief 새 검토는 후보 형상에서 시작한다.
    pub(in crate::workspace::literature) fn candidate() -> Self
    {
        Self { id: Uuid::new_v4(), before: false }
    }

    /// @brief 입력에서 후보 검토를 거쳐 같은 카드로 돌아와도 이전 단추를 재사용하지 않는다.
    pub(in crate::workspace::literature) fn id(self) -> Uuid
    {
        self.id
    }

    /// @brief 닫기 확인을 취소해도 그전에 발행한 명령이 남지 않게 한다.
    pub(in crate::workspace::literature) fn expire(&mut self)
    {
        self.id = Uuid::new_v4();
    }

    /// @brief 기판을 전환할 때마다 검토 해시와 별도로 새 화면을 구별한다.
    fn toggle(&mut self)
    {
        self.expire();
        self.before = !self.before;
    }

    /// @brief 기판에 후보의 새 도체가 보이지 않는 동안은 적용을 허용하지 않는다.
    pub(super) fn before(self) -> bool
    {
        self.before
    }
}

impl Request
{
    /// @brief 검토를 다시 하거나 비교 화면이 바뀌면 같은 입력이라도 이전 명령을 거절한다.
    fn accepts(self, action: Action, frame: Frame, command: Uuid, allowed: bool) -> bool
    {
        if self.frame != frame || self.command != command
        {
            return false;
        }
        match action
        {
            Action::Apply => allowed && !frame.before(),
            Action::Compare => allowed,
            Action::Edit | Action::Refresh | Action::Close => true,
        }
    }

    /// @brief 화면에 표시한 명령과 같은 대상일 때만 단추의 동작을 실행한다.
    pub(super) fn bind(self, button: Stateful<Div>, action: Action, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        button.on_click(cx.listener(move |workspace, _, window, cx|
        {
            self.run(action, workspace, window, cx);
        }))
    }

    /// @brief 검토 결과를 만든 입력과 목표 개정을 다시 확인하고 중복 적용을 막는다.
    fn run(self, action: Action, workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let Some(view) = &mut workspace.literature else
        {
            return;
        };
        if !view.editing || view.closing.is_some() || view.refresh_error.is_some()
        {
            return;
        }
        let Some((input, preview, command)) = &view.preview else
        {
            return;
        };
        let allowed = preview["can_apply"] == true
            && linked_target(&view.context["targets"], &input["target_refs"]).is_some();
        if !self.accepts(action, view.review_frame, *command, allowed) || view.request(cx).as_ref() != Some(input)
        {
            return;
        }
        match action
        {
            Action::Compare =>
            {
                view.review_frame.toggle();
                view.review_controls.scroll.set_offset(Default::default());
                cx.notify();
            }
            Action::Edit => workspace.edit_card(window, cx),
            Action::Refresh => workspace.review_literature(cx),
            Action::Close => workspace.close_literature(window, cx),
            Action::Apply =>
            {
                if input["expected_revision"] != json!(workspace.project.head())
                {
                    view.error = Some("설계 개정이 바뀌었습니다. 문헌 카드를 다시 여세요.".into());
                    cx.notify();
                    return;
                }
                let mut request = input.clone();
                request["preview_hash"] = preview["preview_hash"].clone();
                if let Err(error) = workspace.project.apply_desktop_template(*command, &request)
                {
                    view.error = Some(error.to_string());
                    cx.notify();
                    return;
                }
                view.preview = None;
                view.reset_applied_fields(window, cx);
                workspace.reload_applied(window, cx);
            }
        }
    }
}
