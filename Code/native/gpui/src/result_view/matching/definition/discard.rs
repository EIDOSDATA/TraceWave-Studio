//! @brief 소자 삭제와 작성 취소를 별도로 확인하고, 오래된 명령이 새 소자나 다음 초안에 전달되지 않게 한다.

use super::{Draft, FocusTarget, Workspace, control, focus, section_title, status};
use gpui::{App, Context, Div, FocusHandle, KeyDownEvent, Role, Window, div, prelude::*, rgb};
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 초안과 행의 고정 번호, 표시 당시 순서를 모두 대조한다.
#[derive(Clone, Copy)]
pub(super) struct Target
{
    pub(super) command: Uuid,
    pub(super) index: usize,
    pub(super) position: usize,
}

impl Target
{
    fn matches(self, command: Uuid, position: Option<usize>) -> bool
    {
        self.command == command && position == Some(self.position)
    }

    pub(super) fn current(self, draft: &Draft) -> bool
    {
        self.matches(draft.requests.controls, draft.elements.get(self.index).map(|row| row.position))
    }
}

pub(super) struct Confirmation
{
    token: Uuid,
    target: Option<Target>,
    message: String,
    keep: FocusTarget,
    confirm: FocusTarget,
}

impl Draft
{
    /// @brief 빈 정의 이름을 저장 이름으로 대신하는 공개 요청과 사용자가 직접 입력한 이름을 구분한다.
    pub(super) fn snapshot(&self, cx: &App) -> Option<Value>
    {
        Some(json!([self.request(cx).ok()?, self.definition_name.value(cx).ok()?]))
    }

    /// @brief 확인을 기다리는 동안 원래 화면에서 지연된 명령은 실행하지 않는다.
    pub(super) fn active(&self, command: Uuid) -> bool
    {
        self.requests.controls == command && self.confirmation.is_none()
    }
}

impl Confirmation
{
    pub(super) fn entry_focus(&self) -> FocusHandle
    {
        self.keep.handle()
    }

    /// @brief 기본 동작과 Esc는 모두 계속 편집이며, 확인을 거쳐야만 해당 입력이 사라진다.
    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let token = self.token;
        let action = if self.target.is_some()
        {
            "소자 삭제"
        }
        else
        {
            "초안 버리기"
        };
        let keep = control("matching-discard-keep", "편집 계속", 51)
            .on_click(cx.listener(move |view, _, window, cx| answer(view, token, false, window, cx)));
        let confirm = control("matching-discard-confirm", action, 52)
            .on_click(cx.listener(move |view, _, window, cx| answer(view, token, true, window, cx)));
        // 한 화면에 맞는 확인문은 응답 단추와 함께, 긴 문구는 기본 응답 단추부터 드러낸다.
        self.keep.track_trailing_preview(div().w_full().flex().flex_col().gap_2().p_2()
            .child(section_title("회로 편집 확인"))
            .child(status("matching-discard-message", self.message.clone()).role(Role::Alert)
                .aria_label(self.message.clone()).p_2().bg(rgb(0xfff6e8)).text_color(rgb(0x744300)))
            // 앞선 삭제 확인의 접근성 요청이 다음 확인 단추로 이어지지 않게 한다.
            .child(div().id(format!("matching-confirm-{token}")).flex().flex_wrap().gap_2()
                .child(keep.track_focus(&self.keep.handle())).child(self.confirm.track(confirm))))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
            {
                if event.keystroke.key == "escape"
                {
                    window.prevent_default();
                    cx.stop_propagation();
                    answer(view, token, false, window, cx);
                }
            }))
    }
}

/// @brief 원래 사본과 동일한 초안은 즉시 닫되 조합 중이거나 변경한 입력은 보호한다.
pub(super) fn request(
    workspace: &mut Workspace, command: Uuid, target: Option<Target>, window: &mut Window, cx: &mut Context<Workspace>,
)
{
    let next = workspace.update_results(|view, _|
    {
        let matching = &mut view.matching;
        let draft = matching.draft.as_mut().filter(|draft| draft.active(command))?;
        if target.is_some_and(|row| !row.current(draft))
        {
            return None;
        }
        let Some(input) = draft.snapshot(cx) else
        {
            matching.notice = Some(("한글 입력을 마친 뒤 다시 시도하십시오.".into(), true));
            return None;
        };
        let message = if let Some(row) = target
        {
            let name = draft.elements[row.index].name.value(cx).ok()?;
            let label = super::row::component_label(row.index, row.position);
            format!("{label} ‘{name}’와 해당 입력값을 삭제할까요? 삭제하면 회로를 다시 검토해야 합니다.")
        }
        else if draft.initial.as_ref() == Some(&input)
        {
            matching.draft = None;
            matching.notice = None;
            return Some(matching.new_focus.handle());
        }
        else
        {
            let name = draft.title.value(cx).ok()?.trim();
            let label = if name.is_empty()
            {
                "이름 없는 회로"
            }
            else
            {
                name
            };
            format!("‘{label}’의 변경한 입력과 검토 내용을 버릴까요? 저장된 원본과 과거 결과는 유지됩니다.")
        };
        let dialog = Confirmation
        {
            token: Uuid::new_v4(), target, message,
            keep: FocusTarget::new(51, window, cx),
            confirm: FocusTarget::new(52, window, cx),
        };
        let handle = dialog.entry_focus();
        draft.confirmation = Some(dialog);
        Some(handle)
    }).flatten();
    focus(next, window, cx);
}

/// @brief 같은 확인 요청에 한 번만 응답하며 취소한 경우 기존 검토와 명령 초점을 복원한다.
fn answer(workspace: &mut Workspace, token: Uuid, discard: bool, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view, _|
    {
        let matching = &mut view.matching;
        let draft = matching.draft.as_mut()?;
        let dialog = draft.confirmation.take_if(|dialog| dialog.token == token)?;
        let confirmed = discard && !draft.composing(cx);
        if let Some(target) = dialog.target
        {
            if !target.current(draft)
            {
                return Some(draft.title.handle(cx));
            }
            draft.requests.renew();
            if !confirmed
            {
                return Some(draft.elements[target.index].controls[10].handle());
            }
            draft.elements.remove(target.index);
            draft.review = None;
            matching.notice = None;
            let next = target.index.min(draft.elements.len().saturating_sub(1));
            return Some(draft.elements.get(next).map_or_else(|| draft.check.handle(), |row| row.value.handle(cx)));
        }
        draft.requests.renew();
        if !confirmed
        {
            return Some(draft.cancel.handle());
        }
        matching.draft = None;
        matching.notice = None;
        Some(matching.new_focus.handle())
    }).flatten();
    focus(next, window, cx);
}

#[cfg(test)]
mod tests
{
    use super::{Target, Uuid};

    /// @brief 같은 소자와 검토 결과를 되돌려도 확인 전 초점과 실행 대상을 재사용하지 않는다.
    #[test]
    fn returning_to_a_draft_renews_controls_and_preserves_the_publish_command()
    {
        let mut requests = super::super::Requests::new();
        let command = requests.command;
        let current = |command| Target { command, index: 1, position: 1 };
        let original = current(requests.controls);
        assert!(original.matches(requests.controls, Some(1)));
        requests.renew();
        let reviewed = current(requests.controls);
        assert!(!original.matches(requests.controls, Some(1)));
        requests.renew();
        assert!(!reviewed.matches(requests.controls, Some(1)));
        assert!(!original.matches(requests.controls, Some(1)));
        assert_eq!(requests.command, command);
    }

    /// @brief 삭제로 당겨진 소자는 사라진 소자의 번호로 안내하지 않는다.
    #[test]
    fn shifted_component_keeps_its_input_number_and_shows_current_order()
    {
        use super::super::row::component_label;
        assert_eq!(component_label(15, 15), "16번 소자");
        assert_eq!(component_label(14, 15), "순서 15 · 16번 소자");
        assert_eq!(component_label(0, 15), "순서 1 · 16번 소자");
    }

    /// @brief 중간 행 제거 후 이동한 소자, 사라진 마지막 행과 다음 작성 명령의 같은 번호는 거절한다.
    #[test]
    fn delayed_actions_cannot_retarget_a_replacement_component()
    {
        let command = Uuid::new_v4();
        let target = Target { command, index: 1, position: 1 };
        assert!(target.matches(command, Some(1)));
        assert!(!target.matches(command, Some(2)));
        assert!(!target.matches(command, None));
        assert!(!target.matches(Uuid::new_v4(), Some(1)));
    }
}
