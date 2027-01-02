//! @brief 설치 조건의 선택 목록, 입력과 계산 전 진단을 양쪽 패널과 좁은 창에 맞춘다.

use super::departure::Departure;
use super::{InstallationEditor, Workspace, control, label, named_control, section_title};
use gpui::{Context, Div, Role, Stateful, Window, div, prelude::*, px, relative, rgb};

/// @brief 목록·입력·진단에 같은 여백과 경계를 적용한다.
fn panel() -> Div
{
    div().flex().flex_col().min_w_0().gap_3().p_3()
        .border_1().border_color(rgb(0xd0d8e3)).bg(rgb(0xffffff)).rounded(px(4.))
}

impl InstallationEditor
{
    /// @brief 좁은 창에서는 입력과 진단을 위에서 아래로 펼치고 동작 버튼은 스크롤 밖에 유지한다.
    pub(in crate::workspace) fn render(&self, window: &mut Window, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let dialog = div().id("installation-editor").accessibility_id("installation-editor")
            .role(Role::Dialog).aria_label("설치 조건").w_full().flex_1().min_h_0().flex().flex_col().gap_2()
            .on_key_down(cx.listener(Workspace::installation_key));
        if let Some((action, id)) = self.departure
        {
            return dialog.child(self.confirmation(action, id, cx));
        }
        let width = window.viewport_size().width;
        let narrow = width < px(1024.);
        let issue = self.issue(cx);
        let error = match (&self.error, &issue)
        {
            (Some(message), _) => Some(super::feedback::alert(message,
                crate::workspace::input_review::input_detail(message))),
            (None, Some(issue)) => Some(super::feedback::alert(&issue.original, &issue.guidance)),
            _ => None,
        };
        let inline = narrow && self.review.is_some() && self.applied.is_none();
        let (choices, target) = self.scenarios(inline, cx);
        let center = match &self.review
        {
            Some(review) => self.comparison(review, narrow, target),
            None => self.draft.form(width < px(620.), issue.as_ref().map(|issue| issue.key)),
        };
        let editor = panel().child(center);
        let details = panel().child(self.diagnosis()).child(self.board());
        let row = div().w_full().flex().gap_3().items_start();
        let content = if narrow
        {
            let (first, second) = if self.review.is_some() { (editor, choices) } else { (choices, editor) };
            row.flex_col().child(first.w_full()).child(second.w_full())
                .child(details.w_full()).child(panel().w_full().child(self.sources()))
        }
        else
        {
            row.child(choices.w(relative(0.23)).child(self.sources()))
                .child(editor.flex_1()).child(details.w(relative(0.34)))
        };
        let status = match (self.applied, &self.review)
        {
            (Some(revision), _) => format!("적용한 개정 {revision} · 미저장 · Ctrl+S 저장"),
            (None, Some(_)) => "검토 완료 · 변경 내용을 확인한 뒤 적용하십시오.".to_owned(),
            _ if issue.is_some() => "표시한 항목을 수정한 뒤 설치 조건을 다시 검토하십시오.".to_owned(),
            _ => "미정인 조건도 저장할 수 있습니다. 검토와 적용은 저장과 구분됩니다.".to_owned(),
        };
        dialog.child(crate::heading("installation-title", "기판 설치 조건".into()))
            .child(label("installation-project", format!("{} · 저장 개정 {}", self.title, self.source.revision)))
            .child(div().id("installation-scroll").accessibility_id("installation-scroll")
                .role(Role::Group).aria_label("설치 시나리오와 조건").w_full().min_h_0().flex_1().pr_2()
                .overflow_y_scroll().track_scroll(&self.scroll).child(content))
            .child(div().id("installation-status").accessibility_id("installation-status")
                .role(Role::Status).aria_label(status.clone()).text_sm().child(status))
            .children(error)
            .child(self.actions(cx))
    }

    /// @brief 좁은 검토표로 옮긴 편집 대상은 목록에 다시 넣지 않는다. 다른 후보의 순서는 유지한다.
    fn scenarios(&self, inline: bool, cx: &mut Context<Workspace>) -> (Div, Option<Stateful<Div>>)
    {
        let mut target = None;
        let active = self.source.selection["active_scenario_id"].as_str();
        let mut area = panel().child(section_title("설치 시나리오"))
            .child(label("installation-mode", "편집 대상을 바꿔도 활성 환경은 유지됩니다.".to_owned()))
            .when(active.is_none(), |panel| panel.child(label("installation-pcb", "활성 환경 · 기준 PCB".to_owned())));
        for (index, (id, name)) in self.source.choices.iter().enumerate()
        {
            let id = *id;
            let key = format!("installation-scenario-{id}");
            let state = if active == Some(id.to_string().as_str())
            {
                "활성"
            }
            else
            {
                "비활성"
            };
            let title = format!("{name} · {state} · {id}");
            if id == self.source.scenario && inline
            {
                let caption = format!("편집 대상 · {name} · {state}");
                target = Some(label(key, format!("{caption}\n{id}")).aria_value(format!("{caption} · {id}"))
                    .w_full().px_2().py_1().bg(rgb(0xdceaf8)).text_color(rgb(0x124778)));
            }
            else if id == self.source.scenario
            {
                area = area.child(label(key, format!("편집 대상 · {title}"))
                    .p_2().w_full().bg(rgb(0xdceaf8)).text_color(rgb(0x124778)));
            }
            else if self.review.is_none()
            {
                area = area.child(named_control(key, title, 1 + index as isize).w_full().text_sm()
                    .on_click(cx.listener(move |workspace, _, window, cx|
                    {
                        workspace.leave_installation(Departure::Select(id), window, cx);
                    })));
            }
            else
            {
                area = area.child(label(key, title));
            }
        }
        (area, target)
    }

    /// @brief 적용 전 검토와 적용 후 저장을 같은 초점 위치에서 순차적으로 실행한다.
    fn actions(&self, cx: &mut Context<Workspace>) -> Div
    {
        let primary = if self.applied.is_some()
        {
            control("installation-save", "설치 조건 저장", 40)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.save_installation(window, cx)))
        }
        else if let Some(review) = &self.review
        {
            let command = review.command;
            named_control(format!("installation-apply-{command}"), "검토한 변경 적용", 40)
                .accessibility_id("installation-apply")
                .on_click(cx.listener(move |workspace, _, window, cx| workspace.apply_installation(command, window, cx)))
        }
        else
        {
            control("installation-preview", "설치 조건 검토", 40)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.preview_installation(window, cx)))
        };
        let mut bar = div().w_full().flex().flex_wrap().gap_2()
            .child(primary.track_focus(&self.action_focus).bg(rgb(0xdceaf8)));
        if self.applied.is_none()
        {
            if let Some(review) = &self.review
            {
                let command = review.command;
                bar = bar.child(named_control(format!("installation-edit-{command}"), "입력으로 돌아가기", 41)
                    .accessibility_id("installation-edit")
                    .on_click(cx.listener(move |workspace, _, window, cx|
                    {
                        if let Some(editor) = &mut workspace.installation_editor
                            && editor.review.as_ref().is_some_and(|review| review.command == command)
                        {
                            editor.edit_review(window, cx);
                        }
                    })));
            }
            else
            {
                let selected = self.source.scenario;
                bar = bar.child(control("installation-reset", "입력 되돌리기", 41)
                    .on_click(cx.listener(move |workspace, _, window, cx|
                    {
                        workspace.leave_installation(Departure::Reset(selected), window, cx);
                    })));
            }
        }
        bar.child(control("installation-close", "설계로 돌아가기", 42)
            .on_click(cx.listener(|workspace, _, window, cx| workspace.leave_installation(Departure::Design, window, cx))))
    }
}
