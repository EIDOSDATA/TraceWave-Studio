//! @brief 설치 환경 선택과 검토 결과를 원본 해석 기록과 함께 배치한다.

use super::{Action, ScenarioEditor, Workspace, control, label, named_control, section_title};
use gpui::{Context, Div, KeyDownEvent, Role, Stateful, Window, div, prelude::*, px, relative, rgb};

/// @brief 일반 버튼의 이름에 선택 상태를 담고 UI 자동화 호출을 유지한다.
fn button(id: &'static str, title: &'static str, index: isize, action: Action, cx: &mut Context<Workspace>) -> Stateful<Div>
{
    control(id, title, index).on_click(cx.listener(move |workspace, _, window, cx|
    {
        workspace.scenario_action(action, window, cx);
    }))
}

/// @brief 열별 최소 폭과 여백을 통일한다.
fn area() -> Div
{
    div().min_w_0().flex().flex_col().gap_2().p_3().border_1()
        .border_color(rgb(0xd0d8e3)).rounded(px(4.)).bg(rgb(0xffffff))
}

impl ScenarioEditor
{
    /// @brief 저장한 환경과 적용한 환경을 구별하고 검토 전에는 실제 활성 표시를 유지한다.
    pub(in crate::workspace) fn render(&self, window: &mut Window, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let dialog = div().id("scenario-editor").accessibility_id("scenario-editor")
            .role(Role::Dialog).aria_label("활성 시나리오").w_full().flex_1().min_h_0().flex().flex_col().gap_2()
            .on_key_down(cx.listener(|workspace, event: &KeyDownEvent, window, cx|
            {
                let Some(editor) = &workspace.scenario_editor else
                {
                    return;
                };
                let key = &event.keystroke;
                let action = match key.key.as_str()
                {
                    "escape" if editor.closing.is_some() => Action::Stay,
                    _ if editor.reason(cx).is_err() => return,
                    "escape" => Action::Close,
                    "s" if key.modifiers.control && !key.modifiers.alt => Action::Save,
                    _ => return,
                };
                cx.stop_propagation();
                workspace.scenario_action(action, window, cx);
            }));
        if let Some(closing) = self.closing
        {
            let caption = if closing
            {
                "입력 버리고 창 닫기"
            }
            else
            {
                "입력 버리고 설계로"
            };
            return dialog.child(area().child(section_title("적용하지 않은 시나리오 선택이 있습니다"))
                .child(label("scenario-leave-selection", self.source.describe(self.selected.id)))
                .child(label("scenario-leave-reason", format!("전환 사유  {}", self.reason.read(cx).value())))
                .child(div().flex().flex_wrap().gap_2()
                    .child(button("scenario-stay", "계속 편집", 1, Action::Stay, cx).track_focus(&self.stay_focus))
                    .child(button("scenario-discard", caption, 2, Action::Discard, cx))));
        }
        let (active, status) = match (self.applied, &self.review)
        {
            (Some(id), _) => (self.selected.id, format!("작업 개정 {id}에 활성화 · 미저장 · Ctrl+S 저장")),
            (None, Some(_)) => (self.source.active, "전환 검토 완료 · 적용 전".to_owned()),
            (None, None) => (self.source.active, "후보 선택으로는 활성 환경이 바뀌지 않습니다.".to_owned()),
        };
        let columns = div().w_full().flex().gap_3().items_start();
        let choices = self.choices(cx);
        let details = area().child(self.details());
        let history = area().child(self.origins());
        let contents = if window.viewport_size().width < px(1024.)
        {
            columns.flex_col().child(choices.w_full()).child(details.w_full()).child(history.w_full())
        }
        else
        {
            columns.child(choices.w(relative(0.29))).child(details.flex_1()).child(history.w(relative(0.31)))
        };
        dialog.child(crate::heading("scenario-title", "적층 / 활성 시나리오".into()))
            .child(label("scenario-project", format!("{} · 저장 개정 {}", self.title, self.source.revision)))
            .child(label("scenario-active", format!("현재 활성  {}", self.source.describe(active))))
            .child(div().id("scenario-scroll").w_full().min_h_0().flex_1().pr_2()
                .overflow_y_scroll().track_scroll(&self.scroll).child(contents))
            .child(div().id("scenario-status").accessibility_id("scenario-status")
                .role(Role::Status).aria_label(status.clone()).child(status))
            .when_some(self.error.as_ref(), |panel, error| panel.child(div().id("scenario-error")
                .accessibility_id("scenario-error").role(Role::Alert).aria_label(error.clone())
                .text_color(rgb(0x942b1b)).child(error.clone())))
            .child(self.actions(cx))
    }

    /// @brief 후보 선택과 변경 검토 화면은 같은 시나리오 ID 및 전환 사유를 사용한다.
    fn choices(&self, cx: &mut Context<Workspace>) -> Div
    {
        if self.review.is_some()
        {
            return area().child(section_title("환경 전환"))
                .child(label("scenario-before", format!("저장값  {}", self.source.describe(self.source.active))))
                .child(label("scenario-after", format!("전환 대상  {}", self.source.describe(self.selected.id))))
                .child(label("scenario-change-reason", format!("전환 사유  {}", self.reason.read(cx).value())));
        }
        let choices = self.source.choices.iter().enumerate().map(|(index, item)|
        {
            let id = item.id;
            let key = id.map_or_else(|| "pcb".to_owned(), |id| id.to_string());
            let selected = id == self.selected.id;
            let state = match (id == self.source.active, selected)
            {
                (true, true) => "활성 · 선택됨",
                (true, false) => "활성",
                (false, true) => "후보 · 선택됨",
                (false, false) => "저장됨",
            };
            let title = format!("{} · {state}", self.source.describe(id));
            named_control(format!("scenario-select-{key}"), title, index as isize + 1)
                .when(selected, |button| button.bg(rgb(0xdceaf8)).border_color(rgb(0x125ca5)))
                .on_click(cx.listener(move |workspace, _, window, cx|
                {
                    workspace.scenario_action(Action::Select(id), window, cx);
                }))
        });
        area().child(section_title("설치 환경"))
            .children(choices)
            .child(div().id("scenario-reason-row").anchor_scroll(Some(self.reason_anchor.clone())).child(self.reason.clone()))
    }

    /// @brief 검토 전에는 활성화 명령을 제공하지 않는다.
    fn actions(&self, cx: &mut Context<Workspace>) -> Div
    {
        let primary = match (self.applied, &self.review)
        {
            (Some(_), _) => button("scenario-save", "시나리오 개정 저장", 21, Action::Save, cx),
            (None, Some(_)) => button("scenario-apply", "검토한 환경 활성화", 21, Action::Apply, cx),
            (None, None) => button("scenario-preview", "환경 전환 검토", 21, Action::Preview, cx),
        };
        div().w_full().flex().flex_wrap().gap_2()
            .child(primary.track_focus(&self.action_focus).bg(rgb(0xdceaf8)))
            .when(self.review.is_some() && self.applied.is_none(), |bar| bar
                .child(button("scenario-edit", "선택으로 돌아가기", 22, Action::Edit, cx)))
            .child(button("scenario-close", "설계로 돌아가기", 23, Action::Close, cx))
    }
}
