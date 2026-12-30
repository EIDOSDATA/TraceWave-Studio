//! @brief 개구의 겹친 위치를 고정 영역에서 알리고 원래 입력 행으로 돌아간다.

use super::overlap::Scan;
use super::{SurfaceEditor, Workspace};
use crate::workspace::named_control;
use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*, rgb};

impl SurfaceEditor
{
    /// @brief 검토 화면에서도 해당 행을 다시 편집할 수 있다. 적용 후에는 안내만 표시한다.
    pub(super) fn opening_notice(&self, scan: &Scan, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let title = scan.summary()?;
        let mut notice = div().w_full().flex().flex_wrap().items_center().gap_2().px_2().py_1()
            .border_l_2().border_color(rgb(0x9d480d)).bg(rgb(0xfff1da))
            .child(div().id("surface-opening-overlap").accessibility_id("surface-opening-overlap")
                .role(Role::Status).aria_label(title.clone()).text_sm().text_color(rgb(0x773309))
                .min_w_0().max_w_full().child(title));
        if self.applied.is_some()
        {
            return Some(notice);
        }
        for (index, input) in self.draft.openings.iter().enumerate()
        {
            let Some(partners) = scan.partners(index) else
            {
                continue;
            };
            let handle = input.handle();
            let n = index + 1;
            let action = if self.review.is_some()
            {
                "다시 편집"
            }
            else
            {
                "수정"
            };
            let group = if self.review.is_some() { "surface-open-revisit" } else { "surface-open-edit" };
            let button = named_control(format!("surface-opening-fix-{index}"),
                format!("{n}번 {action}"), 154 + index as isize)
                .aria_label(format!("개구 {n}번 {action} · 중첩 상대 {partners}"))
                .on_click(cx.listener(move |workspace, _, window, cx|
                {
                    workspace.revisit_opening(index, &handle, window, cx);
                }));
            notice = notice.child(div().id(input.row_id(group)).child(button));
        }
        Some(notice)
    }
}

impl Workspace
{
    /// @brief 같은 편집기의 확정된 행만 연다. 수정 전에는 원문과 사유를 그대로 유지한다.
    fn revisit_opening(&mut self, index: usize, handle: &FocusHandle, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.surface_editor else
        {
            return;
        };
        if editor.departure.is_some() || editor.applied.is_some()
            || editor.review.as_ref().is_some_and(|review| review.remove)
        {
            return;
        }
        let Some(input) = editor.draft.openings.get(index) else
        {
            return;
        };
        if &input.handle() != handle || editor.draft.current(cx).is_err()
        {
            return;
        }
        let Some(fields) = editor.opening_fields(cx) else
        {
            return;
        };
        if Scan::read(&fields.openings).partners(index).is_none()
        {
            return;
        }
        editor.review = None;
        input.focus(window, cx);
        cx.notify();
    }
}
