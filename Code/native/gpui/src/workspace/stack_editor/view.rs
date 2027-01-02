//! @brief 기본 적층 원본, 검토 단면과 사용자 입력을 하나의 대화상자에서 비교한다.

use super::model::{Fields, rows};
use uuid::Uuid;
use super::{Departure, StackEditor, Workspace, control, section, table};
use crate::workspace::{label, section_title};
use gpui::{Context, Div, KeyDownEvent, Role, Stateful, Window, div, prelude::*, px, relative, rgb};

pub(super) const SCOPES: [(&str, &str, &str); 3] = [
    ("", "미정", "stack-scope-unknown"),
    ("base", "기본 적층", "stack-scope-base"),
    ("with_surfaces", "표면층 포함", "stack-scope-with-surfaces"),
];

/// @brief 선택 범위와 명목 두께를 현재 값과 같은 형식으로 대조한다.
fn description(fields: &Fields) -> String
{
    let scope = SCOPES.iter().find(|(value, _, _)| *value == fields.scope)
        .map_or("미정", |(_, title, _)| *title);
    format!("{} · 범위 {scope}", section::nominal(&fields.nominal))
}

/// @brief 단면도, 대조표와 입력 영역에 공통 테두리와 여백을 적용한다.
fn area() -> Div
{
    div().min_w_0().flex().flex_col().gap_2().p_2()
        .border_1().border_color(rgb(0xd0d8e3)).rounded(px(4.)).bg(rgb(0xffffff))
}

impl StackEditor
{
    /// @brief 단면과 표를 인접하게 유지하고 선택 요약을 본문 스크롤 밖에 둔다.
    pub(in crate::workspace) fn render(&self, window: &mut Window, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let dialog = div().id(("stack-editor", self.nominal.entity_id())).accessibility_id("stack-editor")
            .role(Role::Dialog).aria_label("기본 적층 검토").w_full().flex_1().min_h_0().flex().flex_col().gap_2()
            .on_key_down(cx.listener(Workspace::stack_key));
        let width = window.viewport_size().width;
        let together = width < px(760.) && width >= window.rem_size() * 32.;
        let comparison = self.selection.comparison(&self.scroll, together && self.departure.is_none());
        if let Some((action, id)) = self.departure
        {
            return dialog.child(self.departure(action, id, cx));
        }
        let report = self.review.as_ref().map_or(&self.source.report, |review| &review.report);
        let diagram = area().child(section::diagram(report, self, &comparison, cx));
        let layers = area().child(table::table(self, &comparison, cx));
        let summary = area().child(section::summary(report));
        let inputs = self.inputs(cx);
        let columns = div().w_full().flex().gap_2().items_start();
        let column = || div().flex().flex_col().min_w_0().gap_2();
        let content = if together
        {
            let pair = div().w_full().flex().gap_2().items_start()
                .child(diagram.w(relative(0.40)).flex_none()).child(layers.flex_1());
            columns.flex_col().child(inputs.w_full()).child(comparison.reveal(pair)).child(summary.w_full())
        }
        else if width < px(760.)
        {
            columns.flex_col().child(inputs.w_full()).child(diagram.w_full())
                .child(layers.w_full()).child(summary.w_full())
        }
        else if width < px(1160.)
        {
            columns.child(column().flex_1().child(diagram).child(layers))
                .child(column().w(relative(0.43)).child(inputs).child(summary))
        }
        else
        {
            columns.child(diagram.w(relative(0.23)))
                .child(column().flex_1().child(layers).child(summary))
                .child(inputs.w(relative(0.32)))
        };
        let status = match (self.applied, &self.review)
        {
            (Some(revision), _) => format!("적용한 개정 {revision} · 미저장 · Ctrl+S 저장"),
            (None, Some(_)) => "단면 검토 완료 · 입력을 변경하면 다시 검토해야 합니다.".to_owned(),
            (None, None) => "저장한 단면 · 변경 내용을 검토한 뒤 적용할 수 있습니다.".to_owned(),
        };
        dialog.child(crate::heading("stack-title", "기판 외부 환경".into()))
            .child(label("stack-project", format!("{} · 저장 개정 {}", self.title, self.source.revision)))
            .child(self.selection.pinned())
            .child(div().id("stack-scroll").accessibility_id("stack-scroll").role(Role::Group)
                .aria_label("기판 단면과 구성 층 및 기본 적층 입력").w_full().min_h_0().flex_1().pr_2()
                .overflow_y_scroll().track_scroll(&self.scroll).child(content))
            .child(div().id("stack-status").accessibility_id("stack-status").role(Role::Status)
                .aria_label(status.clone()).text_sm().child(status))
            .when_some(self.error.as_ref(), |view, error| view.child(
                div().id("stack-error").accessibility_id("stack-error").role(Role::Alert)
                    .aria_label(error.clone()).text_color(rgb(0x942b1b)).child(error.clone())))
            .child(self.actions(cx))
    }

    /// @brief 명목 두께와 변경 사유는 조합을 지원하는 공용 입력기로 받는다.
    fn inputs(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let mut inputs = area().id("stack-inputs")
            .child(section_title("기본 적층"))
            .child(label("stack-original", format!("저장값  {}", description(&self.source.fields))));
        if self.applied.is_none()
        {
            let scopes = SCOPES.into_iter().enumerate().map(|(index, (value, title, id))|
            {
                let selected = self.scope == value;
                let target = &self.scope_targets[index];
                let button = control(id, title, 2 + index as isize).track_focus(&target.focus).role(Role::RadioButton)
                    .aria_selected(selected).aria_toggled(selected.into())
                    .when(selected, |button| button.bg(rgb(0xdceaf8)).border_color(rgb(0x125ca5)))
                    .on_click(cx.listener(move |workspace, _, _, cx|
                    {
                        if let Some(editor) = &mut workspace.stack_editor
                        {
                            editor.scope = value.to_owned();
                            editor.invalidate_review(cx);
                        }
                    }));
                target.track(&self.scroll, button).flex_none()
            });
            inputs = inputs.child(self.nominal_target.track(&self.scroll, self.nominal.clone()).w_full())
                .child(label("stack-nominal-help", "미정으로 두려면 두께를 비우십시오.".to_owned()))
                .child(label("stack-scope-label", "총두께 범위".to_owned()))
                .child(div().id("stack-scopes").role(Role::Group).aria_label("총두께 범위")
                    .flex().flex_wrap().gap_1().children(scopes))
                .child(self.reason_target.track(&self.scroll, self.reason.clone()).w_full());
        }
        if let Some(review) = &self.review
        {
            if let Ok(fields) = Fields::read(&review.report)
            {
                inputs = inputs.child(label("stack-reviewed", format!("검토값  {}", description(&fields))));
            }
            inputs = inputs.child(label("stack-reviewed-reason", format!("변경 사유  {}", review.fields.reason)));
        }
        let original = rows(&self.source.report["fields"]).iter().find(|field| field["key"] == "nominal")
            .map_or(&serde_json::Value::Null, |field| &field["original"]);
        if let Some(parameter) = original["parameter_id"].as_str()
        {
            inputs = inputs.child(label("stack-parameter", format!(
                "두께 매개변수 {parameter} · 명목 두께를 수정하면 직접 입력으로 전환됩니다.")));
        }
        let mut refs = rows(&self.source.report["source_refs"]).iter().collect::<Vec<_>>();
        for source in rows(&original["source_refs"])
        {
            if !refs.contains(&source)
            {
                refs.push(source);
            }
        }
        inputs.child(section_title("저장한 출처와 사유"))
            .when(refs.is_empty(), |panel| panel.child(label("stack-source-empty", "기록 없음".to_owned())))
            .children(refs.into_iter().enumerate().map(|(index, source)|
            {
                let value = source.as_str().map_or_else(|| source.to_string(), str::to_owned);
                label(format!("stack-source-{index}"), value)
            }))
    }

    /// @brief 현재 단계에서 실행할 수 있는 동작만 제공한다.
    fn actions(&self, cx: &mut Context<Workspace>) -> Div
    {
        let primary = if self.applied.is_some()
        {
            control("stack-save", "적층 개정 저장", 6)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.save_stack(window, cx)))
        }
        else if let Some(review) = &self.review
        {
            let command = review.command;
            crate::workspace::named_control(format!("stack-apply-{command}"), "검토한 변경 적용", 6)
                .accessibility_id("stack-apply")
                .on_click(cx.listener(move |workspace, _, window, cx| workspace.apply_stack(command, window, cx)))
        }
        else
        {
            control("stack-preview", "단면과 변경 검토", 6)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.preview_stack(window, cx)))
        };
        div().w_full().flex().flex_wrap().gap_2()
            .child(primary.track_focus(&self.action_focus).bg(rgb(0xdceaf8)))
            .when(self.applied.is_none(), |bar| bar.child(control("stack-reset", "입력 되돌리기", 7)
                .on_click(cx.listener(|workspace, _, window, cx|
                {
                    if workspace.stack_editor.as_mut().is_some_and(|editor|
                        !editor.confirm_departure(Departure::Reset, window, cx))
                    {
                        workspace.reset_stack(window, cx);
                    }
                }))))
            .child(control("stack-close", "설계로 돌아가기", 8)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.close_stack(window, cx))))
    }

    /// @brief 입력을 버리면 이동할 곳과 저장값 복원 여부를 명시한다.
    fn departure(&self, target: Departure, id: Uuid, cx: &mut Context<Workspace>) -> Div
    {
        let action = match target
        {
            Departure::Reset => "입력 버리고 저장값 복원",
            Departure::Window => "입력 버리고 창 닫기",
            Departure::Design => "입력 버리고 설계로",
        };
        area().w_full().child(section_title("적용하지 않은 적층 입력이 있습니다"))
            .child(div().id("stack-leave-details").min_h_0().overflow_y_scroll().flex().flex_col().gap_2()
                .child(label("stack-leave-project", self.title.to_string()))
                .child(label("stack-leave-saved", format!("저장값  {}", description(&self.source.fields))))
                .when_some(self.fields(cx).ok(), |panel, fields| panel
                    .child(label("stack-leave-input", format!("입력값  {}", description(&fields))))
                    .child(label("stack-leave-reason", format!("변경 사유  {}", fields.reason)))))
            .child(div().id(format!("stack-confirm-{id}")).flex().flex_none().flex_wrap().gap_2()
                .child(control("stack-stay", "계속 편집", 1).track_focus(&self.stay_focus)
                    .on_click(cx.listener(move |workspace, _, window, cx| workspace.keep_stack(id, window, cx))))
                .child(control("stack-discard", action, 2)
                    .on_click(cx.listener(move |workspace, _, window, cx| workspace.discard_stack(id, window, cx)))))
    }
}

impl Workspace
{
    /// @brief 한글 조합 중에는 Esc와 저장 키를 적층 명령으로 처리하지 않는다.
    fn stack_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.stack_editor else
        {
            return;
        };
        let key = &event.keystroke;
        if key.key == "escape" && let Some((_, id)) = editor.departure
        {
            self.keep_stack(id, window, cx);
        }
        else if editor.fields(cx).is_err()
        {
            return;
        }
        else if editor.departure.is_none() && matches!(key.key.as_str(), "up" | "down")
            && key.modifiers == Default::default()
            && editor.selection.step(key.key == "down", window, cx)
        {
            cx.stop_propagation();
            return;
        }
        else if key.key == "escape"
        {
            self.close_stack(window, cx);
        }
        else if key.key == "s" && key.modifiers.control && !key.modifiers.alt
        {
            self.save_stack(window, cx);
        }
        else
        {
            return;
        }
        cx.stop_propagation();
    }

    /// @brief 취소 확인을 닫고 사용자 입력과 검토 결과를 유지한다.
    fn keep_stack(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(editor) = &mut self.stack_editor
            && editor.departure.is_some_and(|(_, request)| request == id)
        {
            editor.departure = None;
            let focus = editor.resume_focus.take().unwrap_or_else(|| editor.nominal.read(cx).focus.clone());
            focus.focus(window, cx);
            cx.notify();
        }
    }

    /// @brief 저장된 원본을 바꾸지 않고 입력란만 초기 상태로 되돌린다.
    pub(super) fn reset_stack(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(editor) = &mut self.stack_editor
        {
            if editor.applied.is_some() || editor.fields(cx).is_err()
            {
                return;
            }
            editor.resume_focus = None;
            let initial = &editor.source.fields;
            editor.nominal.update(cx, |note, cx| note.replace_value(&initial.nominal, cx));
            editor.reason.update(cx, |note, cx| note.replace_value("", cx));
            editor.scope = initial.scope.clone();
            editor.review = None;
            editor.error = None;
            editor.nominal.read(cx).focus.clone().focus(window, cx);
            cx.notify();
        }
    }
}
