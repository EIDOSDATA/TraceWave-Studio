//! @brief 선택한 도체의 생성 가정과 생략을 채택 당시 문서에 연결한다.

use gpui::prelude::*;
use crate::workspace::literature::card_title;
use super::{
    Context, Div, FocusTarget, Page, Project, Role, Uuid, Value, Window, Workspace, control, div,
    documents, label, px, rgb, rows, section_title, text,
};

use gpui::AccessibleAction;
use std::rc::Rc;

mod conditions;
mod snapshot;
mod table;

#[cfg(test)]
mod tests;

/// @brief 접기 상태는 한 도체의 출처 창에서만 유지한다.
#[derive(Clone, Copy)]
enum Section
{
    Omitted,
    References,
}

pub(super) struct View
{
    pub(super) heading: FocusTarget,
    omitted: FocusTarget,
    references: FocusTarget,
    show_omitted: bool,
    show_references: bool,
    snapshot: Result<snapshot::Snapshot, String>,
}

impl View
{
    /// @brief 출처를 열 때 한 번만 같은 개정의 목표와 직접 입력 근거를 읽는다.
    pub(super) fn new(
        project: &Project, revision: Uuid, report: &Value, window: &mut Window, cx: &mut Context<Workspace>,
    ) -> Self
    {
        Self {
            heading: FocusTarget::new(54, window, cx),
            omitted: FocusTarget::new(55, window, cx),
            references: FocusTarget::new(56, window, cx),
            show_omitted: true,
            show_references: false,
            snapshot: snapshot::read(project, revision, report),
        }
    }

    /// @brief 출처 본문의 수치와 분리해 문헌 조건과 당시 사용자 판단을 나란히 표시한다.
    pub(super) fn render(&self, record: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let title = format!("{} · 생성 당시 가정", card_title(text(&record["label"])));
        let heading = self.heading.track_section(div().id("geometry-assumptions-heading")
            .accessibility_id("geometry-assumptions-heading").role(Role::Group).aria_label(title.clone())
            .border_b_2().border_color(rgb(0xd5deea)).focus(|style| style.border_color(rgb(0x1464ce)))
            .child(section_title(title)));
        let mut view = div().w_full().min_w_0().flex().flex_col().gap_2()
            .child(heading)
            .child(label("geometry-assumptions-warning",
                "생성 당시의 기록입니다. 현재 설계의 해석·제조·실측 검증 결과와 구분하세요.".to_owned())
                .bg(rgb(0xfff6e4)).p_2())
            .child(label("geometry-source-generated", conditions::generated(record)))
            .child(conditions::conditions(record))
            .child(self.toggle(Section::Omitted, cx))
            .when(self.show_omitted, |panel| panel.child(conditions::omissions(record)))
            .child(conditions::limits(record));
        match &self.snapshot
        {
            Ok(snapshot) => view = view.child(snapshot.render()),
            Err(reason) =>
            {
                view = view.child(div().id("geometry-assumptions-unavailable")
                    .accessibility_id("geometry-assumptions-unavailable").role(Role::Alert)
                    .aria_label(reason.clone()).bg(rgb(0xffeeee)).p_2().child(reason.clone()));
            }
        }
        view.child(self.toggle(Section::References, cx))
            .when(self.show_references, |panel| panel.child(documents::references(record)))
    }

    /// @brief 접기와 펼치기에서 키보드 초점과 접근성 상태를 같은 단추에 유지한다.
    fn toggle(&self, section: Section, cx: &mut Context<Workspace>) -> Div
    {
        let (id, caption, index, open, focus) = match section
        {
            Section::Omitted => (
                "geometry-assumptions-omitted", "생성에서 생략한 항목과 미정 조건", 55, self.show_omitted, &self.omitted,
            ),
            Section::References => (
                "geometry-assumptions-references", "원문 위치와 채택 해시", 56, self.show_references, &self.references,
            ),
        };
        let action = if open { "접기" } else { "펼치기" };
        let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
        {
            let Some(view) = workspace.geometry_properties.as_mut()
                .and_then(|editor| editor.source.as_mut())
                .filter(|view| view.page == Page::Assumptions && view.picking.is_none()) else
            {
                return;
            };
            let panel = &mut view.assumptions;
            match section
            {
                Section::Omitted =>
                {
                    panel.show_omitted = !panel.show_omitted;
                    panel.omitted.focus(window, cx);
                }
                Section::References =>
                {
                    panel.show_references = !panel.show_references;
                    panel.references.focus(window, cx);
                }
            }
            cx.notify();
        }));
        let click = activate.clone();
        focus.track(control(id, caption, index).aria_expanded(open)
            .aria_label(format!("{caption} · {action}")).flex().flex_wrap().gap_2()
            .child(div().text_color(rgb(0x1464ce)).child(action))
            .on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx)))
    }
}
