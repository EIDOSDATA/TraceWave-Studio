//! @brief 입력된 좌표와 검토한 접면 기준을 나란히 표시하고 편집 초점을 본문 안에 둔다.

use super::{CatalogView, PortEditor, ReviewPort, endpoints};
use crate::catalog_view::{Destination, ReviewEditor, ReviewId};
use crate::workspace::{control, label, section_title};
use gpui::{Context, Role, ScrollHandle, div, prelude::*, px, rgb};
use serde_json::Value;

impl PortEditor
{
    /// @brief 검토 때의 접면과 사용자 입력을 구분하고 탭 순서를 두 끝점, 근거, 검토 순으로 고정한다.
    pub(in crate::catalog_view) fn panel(
        &self, port: &ReviewPort, scroll: &ScrollHandle, cx: &mut Context<CatalogView>,
    ) -> gpui::Stateful<gpui::Div>
    {
        let [review, reset, close] = &self.actions;
        // @brief 같은 포트를 다시 열어도 이전 급전 편집기의 접근성 명령은 재사용하지 않는다.
        let editor = self.reason.entity_id();
        let current = move |view: &CatalogView| view.decision.is_none()
            && matches!(&view.editor, Some(ReviewEditor::Port(port)) if port.reason.entity_id() == editor);
        let mut panel = div().id(("catalog-port-input", editor)).accessibility_id("catalog-port-input")
            .role(Role::Group).aria_label("급전 좌표 설정").flex().flex_col().gap_1();
        if let Some(summary) = port.conflicts.summary()
        {
            let message = format!("{} · 이전 검토에서 차단 · {summary}", port.name);
            panel = panel.child(div().id("catalog-port-conflict").accessibility_id("catalog-port-conflict")
                .role(Role::Alert).aria_label(message).bg(rgb(0xffefed)).text_color(rgb(0x952219))
                .px_2().py_1().flex().flex_wrap().items_center().gap_1()
                .child(label("catalog-port-input-name", port.name.clone()))
                .child(format!("· 이전 검토에서 차단 · {summary}")));
        }
        else
        {
            panel = panel.child(label("catalog-port-input-name", port.name.clone()));
        }
        if port.saved["parameter_bound"] == true
        {
            panel = panel.child(label("catalog-port-parameters",
                "좌표 변경을 채택하면 기존 좌표의 매개변수 참조가 입력한 값으로 바뀝니다.".to_owned()));
        }
        for (point, targets) in self.points.iter().zip(&self.point_targets)
        {
            let fields = point.iter().zip(targets).map(|(note, target)| target.track(scroll, note.clone()));
            panel = panel.child(div().grid().grid_cols(3).gap_2().children(fields));
        }
        panel.child(self.reason_target.track(scroll, self.reason.clone()))
            .child(div().flex().flex_wrap().gap_2()
                .child(review.track(scroll, control("catalog-review-port", "급전 변경 검토", 29)
                    .track_focus(&review.focus).bg(rgb(0xdceaf8)).border_color(rgb(0x1464ce))
                    .on_click(cx.listener(move |view, _, window, cx|
                    {
                        if current(view)
                        {
                            view.review_port(false, window, cx);
                        }
                    }))))
                .when(self.has_override, |row| row.child(reset.track(scroll,
                    control("catalog-reset-port", "기존 급전 좌표로 검토", 30).track_focus(&reset.focus)
                        .on_click(cx.listener(move |view, _, window, cx|
                        {
                            if current(view)
                            {
                                view.request(Destination::ResetPort, window, cx);
                            }
                        })))))
                .child(close.track(scroll, control("catalog-close-port", "이전 후보로 돌아가기", 31)
                    .track_focus(&close.focus)
                    .on_click(cx.listener(move |view, _, window, cx|
                    {
                        if current(view)
                        {
                            view.request(Destination::Return, window, cx);
                        }
                    })))))
    }
}

/// @brief 검토를 마치면 해당 급전의 좌표와 남은 접면 문제를 편집 단추 옆에서 확인한다.
pub(in crate::catalog_view) fn port_list(
    ports: &[ReviewPort], updates: Option<&Value>, id: ReviewId, show_controls: bool,
    scroll: &ScrollHandle, cx: &mut Context<CatalogView>,
) -> gpui::Div
{
    let mut list = div().flex().flex_col().gap_1().child(section_title("기존 급전"));
    for (index, port) in ports.iter().enumerate()
    {
        let before = endpoints(&port.saved);
        let mut lines = vec![format!("{} · 기존 {before}", port.name)];
        if let Some(update) = port.update_in(updates)
        {
            lines.push(format!("후보 {}", endpoints(update)));
        }
        let conflict = port.conflicts.summary().map(|detail| format!("차단 · {detail}"));
        let text = lines.iter().chain(&conflict).cloned().collect::<Vec<_>>().join(" · ");
        let values = div().id(("catalog-project-port", index)).accessibility_id(format!("catalog-project-port-{index}"))
            .role(Role::Label).aria_value(text).min_w_0().w_full().flex().flex_col()
            .children(lines.into_iter().map(|line| div().child(line)))
            .when_some(conflict, |values, detail| values.child(div().text_color(rgb(0x952219)).child(detail)));
        let mut row = div().min_w_0().w_full().flex().flex_col().items_start().gap_1().child(values);
        if show_controls
        {
            let edit = div().id(("catalog-edit-port", index)).accessibility_id(format!("catalog-edit-port-{index}"))
                .role(Role::Button).aria_label(format!("{} 좌표 설정", port.name)).track_focus(&port.target.focus)
                .border_1().border_color(rgb(0x8298aa)).px_2().py_0p5().rounded(px(4.)).cursor_pointer()
                .focus(|style| style.border_color(rgb(0x125ba3)).bg(rgb(0xdceaf8))).child("급전 좌표 설정")
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    if id.current(view)
                    {
                        view.edit_port(index, window, cx);
                    }
                }));
            row = row.child(port.target.track(scroll, edit));
        }
        list = list.child(row);
    }
    list
}
