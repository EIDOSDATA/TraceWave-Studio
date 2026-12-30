//! @brief 선택한 도체의 생성 가정과 생략을 채택 당시 문서에 연결한다.

use gpui::prelude::*;
use crate::workspace::literature::card_title;
use super::{
    Context, Div, FocusTarget, Frame, Page, Project, Role, Uuid, Value, Window, Workspace, div,
    documents, label, px, rgb, rows, section_title, text,
};

use gpui::AccessibleAction;
use crate::workspace::named_control_frame;

mod conditions;
mod snapshot;
mod summary;
mod table;
mod target;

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
    /// @brief 출처를 열 때 같은 개정의 목표와 직접 입력 근거를 읽는다.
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

    /// @brief 개정 원문을 다시 검증하고 실패한 경우에도 사용자가 접은 구간은 유지한다.
    pub(super) fn refresh(&mut self, project: &Project, revision: Uuid, report: &Value)
    {
        self.snapshot = snapshot::read(project, revision, report);
    }

    pub(super) fn error(&self) -> Option<&str>
    {
        self.snapshot.as_ref().err().map(String::as_str)
    }

    /// @brief 출처 본문의 수치와 분리해 문헌 조건과 당시 사용자 판단을 나란히 표시한다.
    pub(super) fn render(&self, record: &Value, frame: Frame, cx: &mut Context<Workspace>) -> Div
    {
        let title = format!("{} · 생성 당시 가정", card_title(text(&record["label"])));
        let counts = summary::review_counts(&record["evidence"]);
        let heading = self.heading.track_section(div().id("geometry-assumptions-heading")
            .accessibility_id("geometry-assumptions-heading").role(Role::Group)
            .aria_label(format!("{title} · {counts}")).flex().flex_wrap().items_center().justify_between().gap_2()
            .border_b_2().border_color(rgb(0xd5deea)).focus(|style| style.border_color(rgb(0x1464ce)))
            .child(section_title(title))
            .child(div().text_color(rgb(0x865100)).child(counts.clone())));
        let mut view = div().w_full().min_w_0().flex().flex_col().gap_2()
            .child(heading)
            .child(label("geometry-assumptions-warning",
                "생성 당시의 기록입니다. 현재 설계의 해석·제조·실측 검증 결과와 구분하세요.".to_owned())
                .bg(rgb(0xfff6e4)).p_2())
            .child(label("geometry-source-generated", conditions::generated(record)))
            .children(self.snapshot.iter().flat_map(snapshot::Snapshot::target_summaries))
            .child(conditions::conditions(record))
            .child(self.toggle(Section::Omitted, &counts, frame, cx))
            .when(self.show_omitted, |panel| panel.child(conditions::omissions(record)))
            .child(conditions::limits(record));
        if let Ok(snapshot) = &self.snapshot
        {
            view = view.child(snapshot.render());
        }
        view.child(self.toggle(Section::References, "원문 위치와 채택 해시", frame, cx))
            .when(self.show_references, |panel| panel.child(documents::references(record)))
    }

    /// @brief 접기와 펼치기에서 키보드 초점과 접근성 상태를 같은 단추에 유지한다.
    fn toggle(&self, section: Section, caption: &str, frame: Frame, cx: &mut Context<Workspace>) -> Div
    {
        let (id, index, open, focus, subject) = match section
        {
            Section::Omitted => ("geometry-assumptions-omitted", 55, self.show_omitted, &self.omitted, "생략과 미정 "),
            Section::References => ("geometry-assumptions-references", 56, self.show_references, &self.references, ""),
        };
        let (verb, action) = if open
        {
            ("접기", AccessibleAction::Collapse)
        }
        else
        {
            ("펼치기", AccessibleAction::Expand)
        };
        let command = format!("{subject}{verb}");
        let button = named_control_frame(id, format!("{caption} · {command}"), index).aria_expanded(open)
            .flex().flex_wrap().items_center().justify_between().gap_2()
            .child(caption.to_owned())
            .child(div().text_color(rgb(0x125ca5)).child(command));
        let button = frame.bind_action(button, Some(action), cx, move |workspace, window, cx|
        {
            let Some(view) = workspace.geometry_properties.as_mut()
                .and_then(|editor| editor.source.as_mut())
                .filter(|view| view.page == Page::Assumptions) else
            {
                return;
            };
            let panel = &mut view.assumptions;
            let (visible, target) = match section
            {
                Section::Omitted => (&mut panel.show_omitted, &panel.omitted),
                Section::References => (&mut panel.show_references, &panel.references),
            };
            if *visible != open
            {
                return;
            }
            *visible = !open;
            view.frame = Frame::new();
            target.focus_after_layout(&workspace.scroll, window, cx);
            cx.notify();
        });
        if open
        {
            focus.track_section(button)
        }
        else
        {
            focus.track(button)
        }
    }
}
