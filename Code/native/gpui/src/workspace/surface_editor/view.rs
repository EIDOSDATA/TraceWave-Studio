//! @brief 표면층의 원본, 피복과 개구, 적용 검토를 한 작업 화면에 배치한다.

use super::departure::Departure;
use super::{SurfaceEditor, Workspace, control, label};
use gpui::{Context, Div, Role, Stateful, Window, div, prelude::*, px, relative, rgb};

/// @brief 좁은 폭에서도 내용 전체를 줄바꿈할 수 있게 한다.
pub(super) fn area() -> Div
{
    div().flex().flex_col().gap_2().min_w_0().border_1().border_color(rgb(0xd0d8e3))
        .bg(rgb(0xffffff)).p_2().rounded(px(4.))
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
        let (preview, notice) = self.opening_preview(cx);
        let (source, middle, right) = if self.review.is_some()
        {
            (area().child(self.source_summary()), self.comparison(), self.extent().child(preview))
        }
        else
        {
            (self.records(cx), self.dimensions(cx), self.options(preview, cx))
        };
        let columns = div().w_full().flex().items_start().gap_2();
        let width = window.viewport_size().width;
        let content = if width < px(760.)
        {
            columns.flex_col().child(source.w_full()).child(middle.w_full()).child(right.w_full())
        }
        else if width < px(900.)
        {
            columns.child(div().flex_1().min_w_0().flex().flex_col().gap_2().child(source).child(middle))
                .child(right.w(relative(0.5)))
        }
        else
        {
            let (list_width, option_width) = if width < px(1160.)
            {
                (0.27, 0.38)
            }
            else
            {
                (0.25, 0.36)
            };
            columns.child(source.w(relative(list_width))).child(middle.flex_1()).child(right.w(relative(option_width)))
        };
        let status = match (&self.applied, &self.review)
        {
            (Some(receipt), _) => format!("적용한 개정 {} · 미저장 · Ctrl+S 저장", receipt.new_revision),
            (_, Some(review)) if review.remove => "삭제 검토 · 적용하면 이 표면층의 개구도 사라집니다.".to_owned(),
            (_, Some(_)) => "검토 완료 · 저장한 원본과 변경 내용을 확인하십시오.".to_owned(),
            _ => "미적용 입력 · 표시와 출력, 해석 포함 범위를 따로 확인하십시오.".to_owned(),
        };
        dialog.child(div().w_full().flex().flex_wrap().items_center().gap_2()
            .child(div().id("surface-title").accessibility_id("surface-title").role(Role::Heading)
                .aria_level(1).aria_label("표면층과 개구").text_size(gpui::rems(1.5)).child("표면층과 개구"))
            .child(label("surface-project", format!("{} · 저장 개정 {}", self.title, self.source.revision))
                .min_w_0().max_w_full()))
            .when_some(notice, |dialog, notice| dialog.child(notice))
            .child(div().id("surface-scroll").accessibility_id("surface-scroll").role(Role::Group)
                .aria_label("표면층 원본과 변경 내용 및 개구 배치").w_full().min_h_0().flex_1().pr_2()
                .overflow_y_scroll().track_scroll(&self.scroll).child(content))
            .child(div().id("surface-status").accessibility_id("surface-status").role(Role::Status)
                .aria_label(status.clone()).text_sm().child(status))
            .when_some(self.error.as_ref(), |panel, error| panel.child(div().id("surface-error")
                .accessibility_id("surface-error").role(Role::Alert).aria_label(error.clone())
                .text_color(rgb(0x942b1b)).child(error.clone())))
            .child(self.actions(cx))
    }

    /// @brief 검토한 뒤에만 적용을 제공하고 게시한 뒤에는 저장을 재시도할 수 있다.
    fn actions(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        // @brief 같은 층을 다시 검토해도 이전 후보의 접근성 명령을 이어받지 않는다.
        let group = self.review.as_ref().map_or(uuid::Uuid::nil(), |review| review.command);
        let mut bar = div().id(format!("surface-actions-{group}")).w_full().flex().flex_wrap().gap_2();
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
            let command = review.command;
            let current = move |workspace: &Workspace| workspace.surface_editor.as_ref().is_some_and(|editor|
                editor.departure.is_none() && editor.applied.is_none()
                    && editor.review.as_ref().is_some_and(|review| review.command == command));
            bar = bar.child(control("surface-apply", caption, 150).track_focus(&self.action_focus)
                .on_click(cx.listener(move |workspace, _, window, cx|
                {
                    if current(workspace)
                    {
                        workspace.apply_surface(window, cx);
                    }
                })))
                .child(control("surface-edit", "입력으로 돌아가기", 151)
                    .on_click(cx.listener(move |workspace, _, window, cx|
                    {
                        if current(workspace) && let Some(editor) = &mut workspace.surface_editor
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
                        workspace.leave_surface(Departure::Reset(record), window, cx);
                    })));
        }
        bar.child(control("surface-close", "설계로 돌아가기", 153)
            .on_click(cx.listener(|workspace, _, window, cx| workspace.leave_surface(Departure::Design, window, cx))))
    }
}
