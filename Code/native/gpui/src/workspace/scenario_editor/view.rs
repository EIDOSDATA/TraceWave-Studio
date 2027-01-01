//! @brief 설치 환경 선택과 검토 결과를 원본 해석 기록과 함께 배치한다.

use super::{Action, ScenarioEditor, Workspace, control, label, named_control_frame, section_title};
use gpui::{Context, Div, KeyDownEvent, Role, Stateful, Window, div, prelude::*, px, relative, rgb};

/// @brief 열별 최소 폭과 여백을 통일한다.
pub(super) fn area() -> Div
{
    div().min_w_0().flex().flex_col().gap_2().p_3().border_1()
        .border_color(rgb(0xd0d8e3)).rounded(px(4.)).bg(rgb(0xffffff))
}

impl ScenarioEditor
{
    /// @brief 같은 이름의 단추가 다시 보여도 해당 화면에서 발급한 요청만 받는다.
    pub(super) fn button(&self, id: &'static str, title: &'static str, index: isize, action: Action,
        cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let request = self.selected.request;
        control(id, title, index).on_click(cx.listener(move |workspace, _, window, cx|
        {
            if workspace.scenario_editor.as_ref().is_some_and(|editor| editor.selected.request == request)
            {
                workspace.scenario_action(action, window, cx);
            }
        }))
    }

    /// @brief 저장한 환경과 적용한 환경을 구별하고 검토 전에는 실제 활성 표시를 유지한다.
    pub(in crate::workspace) fn render(&self, window: &mut Window, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let dialog = div().id("scenario-editor").accessibility_id("scenario-editor")
            .role(Role::Dialog).aria_label(self.caption()).w_full().flex_1().min_h_0().flex().flex_col().gap_2()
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
                    _ if editor.reason(cx).is_err()
                        || editor.creation.as_ref().is_some_and(|draft| draft.input(cx).is_err()) => return,
                    "escape" => Action::Close,
                    "s" if key.modifiers.control && !key.modifiers.alt => Action::Save,
                    _ => return,
                };
                cx.stop_propagation();
                workspace.scenario_action(action, window, cx);
            }));
        if let Some(closing) = self.closing
        {
            return self.confirmation(dialog, closing, cx);
        }
        if let Some(draft) = &self.creation
        {
            return self.create_dialog(draft, dialog, window, cx);
        }
        let (active, status) = match (self.applied, &self.review)
        {
            (Some(id), _) => (self.selected.id, format!("작업 개정 {id}에 활성화 · 미저장 · Ctrl+S 저장")),
            (None, Some(_)) => (self.source.active, "전환 검토 완료 · 적용 전 · 과거 해석과 측정 기록은 유지됩니다.".to_owned()),
            (None, None) if self.source.choices.len() == 1 =>
            {
                (None, "설치 조건과 외부 물체를 지정하려면 먼저 설치 시나리오를 추가하십시오.".to_owned())
            }
            (None, None) if self.selected.id != self.source.active => (self.source.active, self.selected.selection_status()),
            (None, None) => (self.source.active, "후보 선택으로는 활성 환경이 바뀌지 않습니다.".to_owned()),
        };
        let columns = div().w_full().flex().gap_3().items_start();
        let choices = self.choices(window, cx);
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
        self.with_status(dialog, contents, active, status).child(self.actions(cx))
    }

    /// @brief 화면 아래에 항상 결정을 남기고 긴 이름과 사유만 스크롤한다.
    fn confirmation(&self, dialog: Stateful<Div>, closing: bool, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let (heading, selection, reason, discard) = if let Some(draft) = &self.creation
        {
            let name = draft.name.note.read(cx).value();
            let reason = draft.reason.note.read(cx).value();
            ("추가하지 않은 설치 시나리오가 있습니다", format!("새 이름  {name}"),
                format!("추가 사유  {reason}"), "입력 버리고 추가 취소")
        }
        else
        {
            ("적용하지 않은 시나리오 선택이 있습니다", self.source.describe(self.selected.id),
                format!("전환 사유  {}", self.reason.read(cx).value()), "입력 버리고 설계로")
        };
        let caption = if closing
        {
            "입력 버리고 창 닫기"
        }
        else
        {
            discard
        };
        dialog.child(section_title(heading))
            .child(div().id("scenario-discard-scroll").w_full().flex_1().min_h_0().overflow_y_scroll()
                .child(area().child(label("scenario-leave-selection", selection))
                    .child(label("scenario-leave-reason", reason))))
            .child(div().id(format!("scenario-confirm-{}", self.selected.request)).flex_none().flex().flex_wrap().gap_2()
                .child(self.button("scenario-stay", "계속 편집", 1, Action::Stay, cx).track_focus(&self.stay_focus))
                .child(self.button("scenario-discard", caption, 2, Action::Discard, cx)))
    }

    /// @brief 제목과 대화상자 접근성 이름에 현재의 작업을 표시한다.
    fn caption(&self) -> &'static str
    {
        if self.creation.is_some()
        {
            "새 설치 시나리오"
        }
        else
        {
            "활성 설치 시나리오"
        }
    }

    /// @brief 생성과 활성화 화면의 공통 위치에 현재 개정과 활성 환경, 오류를 표시한다.
    pub(super) fn with_status(&self, dialog: Stateful<Div>, contents: Div, active: Option<uuid::Uuid>,
        status: String) -> Stateful<Div>
    {
        dialog.child(crate::heading("scenario-title", self.caption().into()))
            .child(label("scenario-project", format!("{} · 저장 개정 {}", self.title, self.source.revision)))
            .child(label("scenario-active", format!("현재 활성  {}", self.source.describe(active))))
            .child(div().id("scenario-scroll").accessibility_id("scenario-scroll")
                .role(Role::Group).aria_label("설치 환경과 저장한 해석 입력").w_full().min_h_0().flex_1().pr_2()
                .overflow_y_scroll().track_scroll(&self.scroll).child(contents))
            .child(div().id("scenario-status").accessibility_id("scenario-status")
                .role(Role::Status).aria_label(status.clone()).child(status))
            .when_some(self.error.as_ref(), |panel, error| panel.child(div().id("scenario-error")
                .accessibility_id("scenario-error").role(Role::Alert).aria_label(error.clone())
                .text_color(rgb(0x942b1b)).child(error.clone())))
    }

    /// @brief 후보 선택과 변경 검토 화면은 같은 시나리오 ID 및 전환 사유를 사용한다.
    fn choices(&self, window: &Window, cx: &mut Context<Workspace>) -> Div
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
            let title = format!("{} · {state}", item.description());
            let target = &self.choices_focus[index];
            let row = named_control_frame(format!("scenario-select-{key}"), title, index as isize + 1)
                .track_focus(&target.focus).w_full()
                .child(item.list_caption(state))
                .when(selected, |button| button.bg(rgb(0xdceaf8)).border_color(rgb(0x125ca5)))
                .on_click(cx.listener(move |workspace, _, window, cx|
                {
                    workspace.scenario_action(Action::Select(id), window, cx);
                }));
            let reveal = if selected && self.conditions_focus.is_focused(window) { &self.returned_choice } else { target };
            reveal.track(&self.scroll, row).w_full()
        });
        area().child(section_title("설치 환경"))
            .children(choices)
            .when(self.source.choices.len() > 1, |panel|
            {
                let row = div().id("scenario-reason-row").w_full().child(self.reason.clone());
                panel.child(self.reason_target.track(&self.scroll, row))
            })
    }

    /// @brief 검토 전에는 활성화 명령을 제공하지 않는다.
    fn actions(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let primary = match (self.applied, &self.review)
        {
            (Some(_), _) => self.button("scenario-save", "시나리오 개정 저장", 21, Action::Save, cx),
            (None, Some(_)) => self.button("scenario-apply", "검토한 환경 활성화", 21, Action::Apply, cx),
            (None, None) if self.source.choices.len() == 1 =>
            {
                self.button("scenario-new", "새 설치 시나리오", 21, Action::New, cx)
            }
            (None, None) => self.button("scenario-preview", "환경 전환 검토", 21, Action::Preview, cx),
        };
        let request = self.selected.request;
        div().id(format!("scenario-actions-{request}")).w_full().flex().flex_wrap().gap_2()
            .child(primary.track_focus(&self.action_focus).bg(rgb(0xdceaf8)))
            .when_some(self.installation_candidate().filter(|_| self.review.is_none()), |bar, id| bar
                .child(control("scenario-open-installation", "선택한 설치 조건 열기", 22)
                    .track_focus(&self.conditions_focus)
                    .on_click(cx.listener(move |workspace, _, window, cx|
                    {
                        if workspace.scenario_editor.as_ref().is_some_and(|editor|
                            editor.selected.request == request && editor.review.is_none())
                        {
                            workspace.open_selected_conditions(id, window, cx);
                        }
                    }))))
            .when(self.source.choices.len() > 1 && self.review.is_none(), |bar| bar
                .child(self.button("scenario-new", "새 설치 시나리오", 23, Action::New, cx)))
            .when(self.review.is_some() && self.applied.is_none(), |bar| bar
                .child(self.button("scenario-edit", "선택으로 돌아가기", 22, Action::Edit, cx)))
            .child(self.button("scenario-close", "설계로 돌아가기", 24, Action::Close, cx))
    }
}
