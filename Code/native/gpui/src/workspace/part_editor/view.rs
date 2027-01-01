//! @brief 외부 물체 선택, 배치와 원본 검토 영역을 창 너비에 맞춰 배치한다.

use super::panels::panel;
use super::{Departure, PartEditor, Workspace, control, label};
use gpui::{Context, Div, Role, Stateful, Window, div, prelude::*, px, relative, rgb};

impl PartEditor
{
    /// @brief 긴 입력 양식을 스크롤해도 현재 물체와 원본 파일을 제목 옆에서 확인한다.
    fn heading(&self) -> Div
    {
        let title = div().w_full().min_w_0().flex().items_center().gap_3()
            .child(crate::heading("part-title", "외부 물체".into()));
        let Some(id) = self.source.id else
        {
            return title;
        };
        let mut caption = format!("{:.8} · {}", id.to_string(), self.object_name());
        if let Some(file) = self.source.report["step"]["name"].as_str()
        {
            caption.push_str(" · ");
            caption.push_str(file);
        }
        title.child(label("part-subject", caption).min_w_0().flex_1().truncate().text_color(rgb(0x104c80)))
    }

    /// @brief 편집 단계에 따라 검토, 적용 또는 명시 저장 중 하나만 제공한다.
    pub(in crate::workspace) fn render(&self, window: &mut Window, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let dialog = div().id(("part-editor", self.draft.id()))
            .accessibility_id("part-editor").role(Role::Dialog)
            .aria_label("외부 물체와 봉인 STEP").flex_1().min_h_0().w_full().flex().flex_col().gap_2()
            .on_key_down(cx.listener(Workspace::part_key));
        if let Some(decision) = self.departure
        {
            return dialog.child(self.confirmation(decision, cx));
        }
        if let Some(import) = &self.import
        {
            return dialog.child(self.import_view(import, window, cx));
        }
        let records = self.records(cx);
        let content = if self.source.id.is_none()
        {
            records.w_full()
        }
        else
        {
            let middle = if self.review.is_some()
            {
                self.comparison()
            }
            else
            {
                self.inputs(window.viewport_size().width >= px(1150.), cx)
            };
            let inspection = self.inspection_target.track(&self.scroll, self.inspection_panel(cx));
            let right = panel().child(inspection);
            let columns = div().w_full().flex().items_start().gap_3();
            if window.viewport_size().width < px(1024.)
            {
                columns.flex_col().child(records.w_full()).child(middle.w_full()).child(right.w_full())
            }
            else
            {
                columns.child(records.w(relative(0.26))).child(middle.flex_1()).child(right.w(relative(0.31)))
            }
        };
        let status = match (self.applied, &self.review, self.source.id)
        {
            (Some(revision), _, _) => format!("적용한 개정 {revision} · 미저장 · Ctrl+S 저장"),
            (_, Some(_), _) => "변경 검토 · 적용하기 전에 위치와 포함 범위를 확인하십시오.".to_owned(),
            (_, _, None) => "새 STEP 가져오기로 설치 시나리오에 외부 물체를 추가할 수 있습니다.".to_owned(),
            _ => "기존 물체 편집 · 배치를 변경해도 봉인 STEP 원본은 유지됩니다.".to_owned(),
        };
        dialog.child(self.heading())
            .child(label("part-project", format!("{} · 저장 개정 {}", self.title, self.source.revision)))
            .child(div().id("part-scroll").accessibility_id("part-scroll").role(Role::Group)
                .aria_label("외부 물체 배치와 봉인 STEP").flex_1().min_h_0().w_full().pr_2().overflow_y_scroll()
                .track_scroll(&self.scroll).child(content))
            .child(div().id("part-status").accessibility_id("part-status").role(Role::Status)
                .aria_label(status.clone()).text_sm().child(status))
            .when_some(self.error.as_ref(), |panel, error| panel.child(div().id("part-error")
                .accessibility_id("part-error").role(Role::Alert).aria_label(error.clone())
                .text_color(rgb(0x942b1b)).child(error.clone())))
            .child(div().id(format!("part-actions-{}", self.review.as_ref().map_or(uuid::Uuid::nil(), |r| r.command)))
                .w_full().flex_none().child(self.actions(cx)))
    }

    /// @brief 검토 단계에서 입력으로 돌아가면 기존 명령을 폐기한다.
    pub(super) fn actions(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut bar = div().w_full().flex().flex_wrap().gap_2();
        if self.applied.is_some()
        {
            bar = bar.child(control("part-save", "외부 물체 개정 저장", 30).track_focus(&self.action_focus)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.save_part(window, cx))));
        }
        else if let Some(review) = &self.review
        {
            let command = review.command;
            let current = move |workspace: &Workspace| workspace.part_editor.as_ref().is_some_and(|editor|
                editor.departure.is_none() && editor.applied.is_none()
                    && editor.review.as_ref().is_some_and(|review| review.command == command));
            bar = bar.child(control("part-apply", "검토한 변경 적용", 30).track_focus(&self.action_focus)
                .on_click(cx.listener(move |workspace, _, window, cx|
                {
                    if current(workspace)
                    {
                        workspace.apply_part(window, cx);
                    }
                })))
                .child(control("part-edit", "입력으로 돌아가기", 31)
                    .on_click(cx.listener(move |workspace, _, window, cx|
                    {
                        if current(workspace) && let Some(editor) = &mut workspace.part_editor
                        {
                            editor.review = None;
                            editor.error = None;
                            editor.focus_current(window, cx);
                            cx.notify();
                        }
                    })));
        }
        else if self.source.id.is_some()
        {
            bar = bar.child(control("part-preview", "외부 물체 변경 검토", 30).track_focus(&self.action_focus)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.preview_part(window, cx))))
                .child(control("part-reset", "입력 되돌리기", 31)
                    .on_click(cx.listener(|workspace, _, window, cx| workspace.leave_part(Departure::Reset, window, cx))));
        }
        if self.applied.is_none() && self.review.is_none()
        {
            bar = bar.child(control("part-import-open", "새 STEP 가져오기", 32)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.choose_step_import(window, cx))));
        }
        bar.child(control("part-close", "설계로 돌아가기", 33)
            .when(self.source.id.is_none() && self.applied.is_none(), |button| button.track_focus(&self.action_focus))
            .on_click(cx.listener(|workspace, _, window, cx| workspace.leave_part(Departure::Design, window, cx))))
    }
}
