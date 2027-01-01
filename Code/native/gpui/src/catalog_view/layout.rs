//! @brief 자료 종류와 검색 동작을 고정하고 창 너비에 맞춰 목록과 편집 패널을 배치한다.

use super::{CatalogView, Destination, ReviewEditor, TYPES, control, label, material_editor, section_title};
use super::review::{Checks, draft_panel, project_panel};
use gpui::{Context, Role, SharedString, Window, div, prelude::*, px, rems, rgb};

impl Render for CatalogView
{
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement
    {
        crate::preferences::scale(window, cx);
        if let Some(decision) = &self.decision
        {
            return self.decision_panel(decision, cx);
        }
        if self.connection.editing
        {
            return self.connection_panel(cx);
        }
        let narrow = window.viewport_size().width < px(735.);
        let compact = narrow && crate::preferences::current(cx).larger_controls;
        let editing_fields = self.editor.is_some();
        let kinds = TYPES.iter().enumerate().map(|(index, (_, name, _))|
        {
            div().id(("catalog-kind", index)).accessibility_id(format!("catalog-kind-{index}")).role(Role::Tab)
                .aria_label(*name).aria_selected(index == self.kind).tab_index(1 + index as isize)
                .focus(|style| style.border_color(rgb(0x125ba3)))
                .border_1().border_color(rgb(0x8298aa)).px_2().py_1().rounded(px(4.))
                .bg(rgb(0xf8fafc)).cursor_pointer()
                .when(index == self.kind, |tab| tab.bg(rgb(0xdceaf8)).border_color(rgb(0x1464ce)))
                .child(*name).on_click(cx.listener(move |view, _, window, cx| view.start_search(index, window, cx)))
        }).collect::<Vec<_>>();
        let mut body = crate::panel().gap_2().p_3().when(compact, |panel| panel.gap_1().p_1())
            .bg(rgb(0xf1f4f8)).text_color(rgb(0x20344c))
            .child(div().w_full().flex().flex_wrap().items_center().gap_2()
                .child(crate::heading("catalog-title", SharedString::from("기판 설정 · 제조업체 자료")))
                .child(div().flex_1())
                .when(self.page.is_some() && !editing_fields && window.viewport_size().width >= px(640.), |header|
                {
                    let keys = if compact { "↑↓ 이동 · Enter 원문 열기" } else { "↑ ↓ 행 이동 · Enter 원문 열기 · Esc 검색으로" };
                    header.child(label("catalog-keys", keys.into()).text_size(rems(13. / 16.)).text_color(rgb(0x40556c)))
                })
                .child(control("catalog-close", "닫기", 8)
                    .on_click(cx.listener(|view, _, window, cx| view.request(Destination::Close, window, cx)))))
            .child(div().id("catalog-kinds").role(Role::TabList).aria_label("자료 종류")
                .flex().flex_wrap().gap_2().children(kinds))
            .child(div().w_full().flex().items_end().gap_2()
                .child(div().min_w_0().flex_1().child(self.search_fields()))
                .child(control("catalog-search", "자료 검색", 7).bg(rgb(0xdceaf8)).border_color(rgb(0x1464ce))
                    .on_click(cx.listener(|view, _, window, cx| view.start_search(view.kind, window, cx)))));
        let mut rows = div().id("catalog-results").accessibility_id("catalog-results")
            .role(Role::Group).aria_label("선택한 원문과 설정").flex_1().min_w_0().min_h_0().overflow_y_scroll()
            .track_scroll(&self.scroll).flex().flex_col().gap_2().p_2().bg(rgb(0xffffff));
        if let (Some(ReviewEditor::Port(editor)), Some(review)) = (&self.editor, &self.review)
        {
            rows = rows.child(editor.panel(&review.ports[editor.index], &self.scroll, cx));
        }
        if let Some(ReviewEditor::Material(editor)) = &self.editor
        {
            rows = rows.child(editor.panel(&self.scroll, cx));
        }
        if let Some(ReviewEditor::Layer(layer)) = &self.editor
        {
            rows = rows.child(layer.panel(&self.scroll, window.viewport_size().width >= px(532.), cx));
        }
        let checks = self.review.as_ref().filter(|review| !review.input["specification"]["source"].is_null())
            .map(|review| Checks::read(&review.candidate));
        let mut reference = self.reference_panel(checks.as_ref());
        if let Some(visit) = &self.detail
        {
            let detail = &visit.data;
            let raw = &detail["raw"];
            let id = detail["item"]["id"].as_str().unwrap_or("").to_owned();
            let linked = detail["entity"] == "native_templates" && self.kind == 0;
            let actions = div().flex().flex_wrap().items_center().gap_2().child(section_title("원문"))
                .when(detail["entity"] == "stackups", |actions|
                {
                    actions.child(visit.control("catalog-linked-template", "연결된 제조사 표 보기", 18, cx, Self::open_linked))
                })
                .when(linked, |actions|
                {
                    let parent = detail["item"]["stackup_id"].as_str().unwrap_or_default().to_owned();
                    actions.child(visit.control("catalog-back-to-stack", "선택한 적층으로", 18, cx,
                        move |view, window, cx| view.request(Destination::Original(parent.clone(), 0), window, cx)))
                })
                .when(matches!(detail["entity"].as_str(), Some("native_templates" | "observations")), |actions|
                {
                    actions.child(visit.control("catalog-open-draft", "적층 초안 보기", 18, cx,
                        |view, window, cx| view.request(Destination::Draft, window, cx)))
                })
                .when(detail["entity"] == "observations" && self.workspace.is_some() && self.editor.is_none(), |actions|
                {
                    actions.child(visit.control("catalog-edit-material", "관측 물성으로 재료 검토", 19, cx,
                        |view, window, cx| view.request(Destination::Material, window, cx)))
                })
                .when(self.draft.is_some() && self.workspace.is_some() && self.review.is_none() && self.editor.is_none(), |actions|
                {
                    actions.child(visit.control("catalog-review-project", "현재 프로젝트 후보 검토", 19, cx, Self::review_project))
                })
                .when_some(self.review.as_ref().filter(|review| self.editor.is_none()
                    && review.input["specification"]["source"].is_null() && review.candidate["can_apply"] == true)
                    .and_then(|review| Some((review.id, review.candidate["preview_hash"].as_str()?))),
                    |actions, (id, hash)|
                {
                    actions.child(div().id(format!("catalog-material-apply-{}", id.command))
                        .child(super::review::apply_button(id, hash, cx)))
                });
            rows = rows.child(actions);
            if detail["entity"] == "stackups"
            {
                rows = rows.child(super::stack_caption::summary(&detail["item"]));
            }
            if linked
            {
                let name = super::stack_caption::display(detail["item"]["stackup_label"].as_str().unwrap_or("미기록"));
                let count = detail["item"]["layer_count"].as_u64().map_or_else(|| "미정".to_owned(), |n| format!("{n}층"));
                rows = rows.child(label("catalog-linked-stack", format!("연결한 적층 · {name} · {count}")));
            }
            if let Some(revision) = self.applied
            {
                rows = rows.child(label("catalog-applied-revision", format!("채택 개정 {revision} · 본창에서 저장")));
            }
            if let Some(review) = &self.review
            {
                if let Some(checks) = &checks
                {
                    rows = rows.child(project_panel(review, checks, self.editor.is_none(), &self.scroll, cx));
                }
                else
                {
                    if review.deferred.iter().any(Option::is_some)
                    {
                        rows = rows.child(label("catalog-deferred-material",
                            "직접 입력한 물성이 이번 후보에서 제외됐습니다. 재료 검토에서 다시 확인할 수 있습니다.".into())
                            .bg(rgb(0xfff6e8)).p_2());
                    }
                    rows = rows.child(material_editor::review_panel(&review.candidate, &review.input));
                }
                if let Some(hash) = review.candidate["preview_hash"].as_str()
                {
                    rows = rows.child(label("catalog-preview-hash", format!("검토 SHA-256 {hash}")));
                }
            }
            else if let Some(draft) = &self.draft
            {
                rows = rows.child(draft_panel(draft));
            }
            if narrow && let Some(panel) = reference.take()
            {
                rows = rows.child(panel);
            }
            rows = rows
                .child(label("catalog-original-id", id.clone()))
                .child(label("catalog-original-digest", format!("SHA-256 {}", raw["sha256"].as_str().unwrap_or(""))))
                .child(label("catalog-original-text", raw["text"].as_str().unwrap_or("").to_owned()));
            if raw["offset"].as_u64().is_some_and(|offset| offset > 0)
            {
                let first = id.clone();
                rows = rows.child(visit.control("catalog-first-fragment", "원문 처음", 21, cx,
                    move |view, window, cx| view.request(Destination::Original(first.clone(), 0), window, cx)));
            }
            if let Some(offset) = raw["next_offset"].as_u64()
            {
                rows = rows.child(visit.control("catalog-next-fragment", "다음 원문", 21, cx,
                    move |view, window, cx| view.request(Destination::Original(id.clone(), offset as usize), window, cx)));
            }
        }
        let input_error = match &self.editor
        {
            Some(ReviewEditor::Material(editor)) => editor.message(cx),
            Some(ReviewEditor::Layer(layer)) => layer.rejection.as_ref().map(|(_, message)| message.clone()),
            _ => None,
        };
        if let Some(error) = self.failure.as_ref().or(input_error.as_ref())
        {
            body = body.child(div().id("catalog-error").accessibility_id("catalog-error").role(Role::Alert)
                .p_2().bg(rgb(0xffefed)).text_color(rgb(0x952219))
                .aria_label(error.clone()).child(error.clone()));
        }
        let selected = self.detail.is_some();
        let list_height = if editing_fields
        {
            82.
        }
        else
        {
            106.
        };
        // @brief 넓은 창에서만 검색 목록과 변경표 옆에 검토한 후보 단면을 따로 표시한다.
        let side_section = if checks.is_some() && !editing_fields && window.viewport_size().width >= px(1120.)
        {
            reference.take()
        }
        else
        {
            None
        };
        let entries = self.records(cx).p_2().bg(rgb(0xffffff))
            .when(compact, |list| list.gap_1().py_1())
            .when(reference.is_some() && !narrow, |list| list.max_h(px(112.)))
            .when(narrow && selected, |list| list.max_h(px(list_height)))
            .when(!selected || (!narrow && reference.is_none()), |list| list.flex_1());
        let mut sidebar = div().flex().flex_col().gap_2().min_h_0().min_w_0()
            .when(!selected, |pane| pane.flex_1().w_full())
            .when(narrow && selected, |pane| pane.w_full().flex_none())
            .when(!narrow && selected, |pane| pane.w(px(252.))).child(entries);
        if let Some(reference) = reference
        {
            sidebar = sidebar.child(div().id("catalog-reference-panel").flex_1().min_h_0()
                .overflow_y_scroll().bg(rgb(0xffffff)).p_2().child(reference));
        }
        let columns = div().w_full().flex().flex_1().min_h_0().gap_2()
            .when(narrow, |pane| pane.flex_col())
            .child(sidebar).when(selected, |pane| pane.child(rows))
            .when_some(side_section, |pane, section|
            {
                pane.child(div().id("catalog-review-section").accessibility_id("catalog-review-section")
                    .role(Role::Group).aria_label("검토한 후보 단면").w(px(284.)).min_h_0().overflow_y_scroll()
                    .bg(rgb(0xffffff)).p_2().child(section_title("검토한 후보 단면")).child(section))
            });
        body.child(columns).child(self.source_info(cx))
    }
}
