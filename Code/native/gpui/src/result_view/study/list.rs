//! @brief 연구 목록과 보고서의 좌우 배치 및 작은 창의 상하 배치에서 선택한 항목을 드러낸다.

use super::{Project, Selection, StudyView, Tab, array, identity, section_title, status, study_state};
use crate::result_view::{PAGE_SIZE, workbench::command};
use crate::workspace::{Workspace, control, named_control};
use gpui::{Bounds, Context, Div, FocusHandle, Pixels, ScrollAnchor, ScrollHandle, Stateful, Subscription, Window,
    div, prelude::*, px, rgb};

/// @brief 본문 안에 쌓인 목록이 가려진 만큼만 이동하고 별도 좌우 패널은 건드리지 않는다.
fn list_shift(viewport: Bounds<Pixels>, list: Bounds<Pixels>) -> Pixels
{
    if list.left() >= viewport.right() || list.right() <= viewport.left()
        || list.size.height <= px(0.) || viewport.size.height <= px(0.)
    {
        return px(0.);
    }
    if list.top() < viewport.top() || list.size.height > viewport.size.height
    {
        return viewport.top() - list.top();
    }
    (viewport.bottom() - list.bottom()).min(px(0.))
}

/// @brief 목록 안에서 각 보고서와 페이지 단추의 초점을 추적한다.
struct Item
{
    handle: FocusHandle,
    anchor: ScrollAnchor,
    _watch: Subscription,
}

impl Item
{
    /// @brief 보고서에서 목록으로 초점을 옮길 때 바깥 본문과 안쪽 목록을 함께 맞춘다.
    fn new(index: isize, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let handle = cx.focus_handle().tab_index(index).tab_stop(true);
        let anchor = ScrollAnchor::for_handle(scroll.clone());
        let list = scroll.clone();
        let item = anchor.clone();
        let watch = cx.on_focus(&handle, window, move |workspace, window, cx|
        {
            let body = &workspace.scroll;
            let delta = list_shift(body.bounds(), list.bounds());
            if delta != px(0.)
            {
                let mut offset = body.offset();
                offset.y += delta;
                body.set_offset(offset);
            }
            item.scroll_to(window, cx);
            window.on_next_frame(|window, _| window.refresh());
            cx.notify();
        });
        Self { handle, anchor, _watch: watch }
    }

    /// @brief 목록을 다시 그려도 해당 단추의 초점을 유지한다.
    fn track(&self, button: Stateful<Div>) -> Stateful<Div>
    {
        button.track_focus(&self.handle).anchor_scroll(Some(self.anchor.clone()))
    }
}

/// @brief 보존 보고서는 프로젝트 연구의 페이지 수와 관계없이 항상 제공한다.
pub(super) struct StudyList
{
    scroll: ScrollHandle,
    offset: usize,
    rows: [Item; PAGE_SIZE],
    previous: Item,
    next: Item,
    historical: Item,
}

impl StudyList
{
    /// @brief 결과 목록과 같은 페이지 크기로 조작 위치를 만든다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let scroll = ScrollHandle::new();
        Self
        {
            offset: 0,
            rows: std::array::from_fn(|index| Item::new(21 + index as isize, &scroll, window, cx)),
            previous: Item::new(31, &scroll, window, cx),
            next: Item::new(32, &scroll, window, cx),
            historical: Item::new(33, &scroll, window, cx),
            scroll,
        }
    }
}

impl StudyView
{
    /// @brief 재진입 시 같은 연구 식별자를 찾아 기존 항목이 있는 페이지로 돌아간다.
    pub(in crate::result_view) fn list(&mut self, project: &Project)
    {
        self.entries = project.study_list();
        self.linked = None;
        let rows = array(&self.entries["studies"]);
        if let Some(Selection::Native(id)) = self.selected
        {
            let index = rows.iter().position(|row| identity(&row["study_id"]) == Some(id)).unwrap_or(0);
            self.list.offset = index / PAGE_SIZE * PAGE_SIZE;
            self.select(project, Selection::Native(id));
        }
        else if self.list.offset >= rows.len()
        {
            self.list.offset = 0;
        }
    }

    /// @brief 공용 작업대는 왼쪽 패널을 여기에 연결한다.
    pub(in crate::result_view) fn list_scroll(&self) -> &ScrollHandle
    {
        &self.list.scroll
    }

    /// @brief 탭 진입 시 현재 연구 또는 처음 사용 가능한 항목에 초점을 둔다.
    pub(in crate::result_view) fn entry_handle(&self) -> FocusHandle
    {
        if self.selected != Some(Selection::Historical)
        {
            let visible = array(&self.entries["studies"]).iter().skip(self.list.offset).take(PAGE_SIZE);
            let mut first = None;
            for (row, item) in visible.zip(&self.list.rows)
            {
                if let Some(id) = identity(&row["study_id"])
                {
                    if self.selected == Some(Selection::Native(id))
                    {
                        return item.handle.clone();
                    }
                    first.get_or_insert_with(|| item.handle.clone());
                }
            }
            if let Some(handle) = first
            {
                return handle;
            }
        }
        self.list.historical.handle.clone()
    }

    /// @brief 목록 버튼은 선택 여부를 접근성 이름으로 전달하며 실행 동작을 보존한다.
    fn item(
        &self, item: &Item, id: String, title: String, order: isize, selection: Selection, cx: &mut Context<Workspace>,
    ) -> Stateful<Div>
    {
        let selected = self.selected == Some(selection);
        let button = named_control(id, title.clone(), order).text_sm().border_color(rgb(0xd5deea)).bg(rgb(0xffffff))
            .when(selected, |button| button.aria_label(format!("{title} · 선택됨"))
                .bg(rgb(0xe7f1ff)).text_color(rgb(0x1157b3)))
            .focus(|style| style.border_color(rgb(0x1464ce)));
        command(item.track(button), cx, move |view, project|
        {
            if view.tab != Tab::Studies
            {
                return None;
            }
            view.study.select(project, selection);
            Some(view.study.overview.handle())
        })
    }

    /// @brief 목록 페이지를 이동해도 중앙에 열어 둔 원본은 유지한다.
    fn page(&self, next: bool, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let button = if next
        {
            self.list.next.track(control("study-list-next", "다음 연구", 32))
        }
        else
        {
            self.list.previous.track(control("study-list-prev", "이전 연구", 31))
        };
        command(button, cx, move |view, _|
        {
            let study = &mut view.study;
            let total = array(&study.entries["studies"]).len();
            let start = study.list.offset;
            let offset = if next
            {
                start.saturating_add(PAGE_SIZE)
            }
            else
            {
                start.saturating_sub(PAGE_SIZE)
            };
            if offset >= total || offset == start
            {
                return None;
            }
            study.list.offset = offset;
            Some(study.list.rows[0].handle.clone())
        })
    }

    /// @brief 목록의 이름과 상태는 저장된 연구에서 읽고 보존본은 별도 구획에 둔다.
    pub(in crate::result_view) fn render_list(&self, cx: &mut Context<Workspace>) -> Div
    {
        let rows = array(&self.entries["studies"]);
        let offset = self.list.offset;
        let mut panel = div().w_full().min_w_0().p_2().flex().flex_col().gap_2()
            .child(section_title("저장된 격자 연구").text_sm().p_2().bg(rgb(0xf4f7fb)))
            .when(rows.is_empty(), |panel| panel.child(status("study-empty",
                "이 프로젝트에 등록된 격자 연구가 없습니다.".to_owned())));
        for (local, row) in rows.iter().skip(offset).take(PAGE_SIZE).enumerate()
        {
            if let Some(id) = identity(&row["study_id"])
            {
                let name = row["name"].as_str().unwrap_or("격자 연구");
                let state = study_state(&row["state"]);
                let index = local + offset;
                panel = panel.child(self.item(&self.list.rows[local], format!("study-report-{index}"),
                    format!("{name} · {state}"), 21 + local as isize, Selection::Native(id), cx));
            }
        }
        panel.when(rows.len() > PAGE_SIZE, |panel| panel.child(div().flex().flex_wrap().gap_1()
                .when(offset > 0, |row| row.child(self.page(false, cx)))
                .when(offset + PAGE_SIZE < rows.len(), |row| row.child(self.page(true, cx)))))
            .child(section_title("보존 보고서").text_sm().p_2().bg(rgb(0xf4f7fb)))
            .child(self.item(&self.list.historical, "study-historical-ro4350b".to_owned(),
                "RO4350B 도체 손실 정밀 연구".to_owned(), 33, Selection::Historical, cx))
    }
}

#[cfg(test)]
mod tests
{
    use super::{Bounds, list_shift, px};
    use gpui::{point, size};

    /// @brief 긴 판정 근거를 읽은 뒤 처음으로 돌아가도 위아래로 가려진 목록 전체를 노출한다.
    #[test]
    fn reveals_the_stacked_list_when_returning_from_a_report()
    {
        let body = Bounds::new(point(px(140.), px(372.)), size(px(692.), px(259.)));
        let shift = |top| list_shift(body, Bounds::new(point(px(155.), px(top)), size(px(662.), px(192.))));
        assert_eq!(shift(-568.), px(940.));
        assert_eq!(shift(390.), px(0.));
        assert_eq!(shift(450.), px(-11.));
        assert_eq!(shift(372.), px(0.));
    }

    /// @brief 독립 패널의 좌우를 바꾸거나 아직 목록 높이가 없을 때 보고서의 읽던 위치를 유지한다.
    #[test]
    fn leaves_side_panels_and_unmeasured_lists_alone()
    {
        let body = Bounds::new(point(px(248.), px(180.)), size(px(900.), px(700.)));
        for x in [0., 1148.]
        {
            let side = Bounds::new(point(px(x), px(100.)), size(px(248.), px(700.)));
            assert_eq!(list_shift(body, side), px(0.));
        }
        assert_eq!(list_shift(body, Bounds::new(point(px(260.), px(0.)), size(px(600.), px(0.)))), px(0.));
    }
}
