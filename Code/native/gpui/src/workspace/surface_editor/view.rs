//! @brief 표면층의 원본, 피복과 개구, 적용 검토를 한 작업 화면에 배치한다.

use super::departure::Departure;
use super::{SurfaceEditor, Workspace, control, label};
use gpui::{Context, Div, Role, Stateful, Window, div, prelude::*, px, relative, rgb};

/// @brief 좁은 폭에서도 내용 전체를 줄바꿈할 수 있게 한다.
pub(super) fn area() -> Div
{
    div().flex().flex_col().gap_2().min_w_0().border_1().border_color(rgb(0xd0d8e3))
        .bg(rgb(0xffffff)).p_3().rounded(px(4.))
}

impl SurfaceEditor
{
    /// @brief 한 편집기에서 입력과 검토를 구별하고 좁은 창에서는 영역을 세로로 배치한다.
    pub(in crate::workspace) fn render(&self, window: &mut Window, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let dialog = div().id("surface-editor").accessibility_id("surface-editor").role(Role::Dialog)
            .aria_label("표면층과 개구").w_full().flex_1().min_h_0().flex().flex_col().gap_2()
            .on_key_down(cx.listener(Workspace::surface_key));
        if let Some(action) = self.departure
        {
            return dialog.child(self.confirmation(action, cx));
        }
        let (source, middle, right) = if self.review.is_some()
        {
            (area().child(self.source_summary()), self.comparison(), self.extent())
        }
        else
        {
            (self.records(cx), self.dimensions(cx), self.options(cx))
        };
        let columns = div().w_full().flex().items_start().gap_3();
        let content = if window.viewport_size().width < px(1024.)
        {
            columns.flex_col().child(source.w_full()).child(middle.w_full()).child(right.w_full())
        }
        else
        {
            columns.child(source.w(relative(0.25))).child(middle.flex_1()).child(right.w(relative(0.36)))
        };
        let status = match (&self.applied, &self.review)
        {
            (Some(receipt), _) => format!("적용한 개정 {} · 미저장 · Ctrl+S 저장", receipt.new_revision),
            (_, Some(review)) if review.remove => "삭제 검토 · 적용하면 이 표면층의 개구도 사라집니다.".to_owned(),
            (_, Some(_)) => "검토 완료 · 저장한 원본과 변경 내용을 확인하십시오.".to_owned(),
            _ => "미적용 입력 · 표시와 출력, 해석 포함 범위를 따로 확인하십시오.".to_owned(),
        };
        dialog.child(crate::heading("surface-title", "적층 / 표면층과 개구".into()))
            .child(label("surface-project", format!("{} · 저장 개정 {}", self.title, self.source.revision)))
            .child(div().id("surface-scroll").w_full().min_h_0().flex_1().pr_2()
                .overflow_y_scroll().track_scroll(&self.scroll).child(content))
            .child(div().id("surface-status").accessibility_id("surface-status").role(Role::Status)
                .aria_label(status.clone()).text_sm().child(status))
            .when_some(self.error.as_ref(), |panel, error| panel.child(div().id("surface-error")
                .accessibility_id("surface-error").role(Role::Alert).aria_label(error.clone())
                .text_color(rgb(0x942b1b)).child(error.clone())))
            .child(self.actions(cx))
    }

    /// @brief 검토한 뒤에만 적용을 제공하고 게시한 뒤에는 저장을 재시도할 수 있다.
    fn actions(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut bar = div().w_full().flex().flex_wrap().gap_2();
        if self.applied.is_some()
        {
            bar = bar.child(control("surface-save", "표면층 개정 저장", 150).track_focus(&self.action_focus)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.save_surface(window, cx))));
        }
        else if let Some(review) = &self.review
        {
            let caption = if review.remove
            {
                "검토한 삭제 적용"
            }
            else
            {
                "검토한 변경 적용"
            };
            bar = bar.child(control("surface-apply", caption, 150).track_focus(&self.action_focus)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.apply_surface(window, cx))))
                .child(control("surface-edit", "입력으로 돌아가기", 151)
                    .on_click(cx.listener(|workspace, _, window, cx|
                    {
                        if let Some(editor) = &mut workspace.surface_editor
                        {
                            editor.review = None;
                            editor.error = None;
                            editor.focus_input(window, cx);
                            cx.notify();
                        }
                    })));
        }
        else
        {
            let record = self.source.id;
            bar = bar.child(control("surface-preview", "표면층 변경 검토", 150).track_focus(&self.action_focus)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.preview_surface(false, window, cx))))
                .when(record.is_some(), |bar| bar.child(control("surface-remove", "표면층 삭제 검토", 151)
                    .on_click(cx.listener(|workspace, _, window, cx| workspace.preview_surface(true, window, cx)))))
                .child(control("surface-reset", "입력 되돌리기", 152)
                    .on_click(cx.listener(move |workspace, _, window, cx|
                    {
                        if workspace.surface_editor.as_ref().is_some_and(|editor| editor.draft.current(cx).is_ok())
                        {
                            workspace.load_surface(record, window, cx);
                        }
                    })));
        }
        bar.child(control("surface-close", "설계로 돌아가기", 153)
            .on_click(cx.listener(|workspace, _, window, cx| workspace.leave_surface(Departure::Design, window, cx))))
    }
}
