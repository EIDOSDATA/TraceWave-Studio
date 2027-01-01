//! @brief 초점이 옮겨진 컨트롤을 도크를 제외한 실제 작업 영역 안에 표시한다.

use super::Workspace;
use gpui::{Bounds, Context, Div, FocusHandle, Pixels, ScrollHandle, Stateful, Subscription, Window, div, prelude::*, px};
use std::cell::Cell;
use std::rc::Rc;

/// @brief 대상의 위치를 미리 추정하지 않고 복귀한 화면의 첫 배치에서 측정한다.
pub(crate) struct FocusTarget
{
    handle: FocusHandle,
    pending: Rc<Cell<Option<ScrollHandle>>>,
    _watch: Subscription,
}

impl FocusTarget
{
    pub(crate) fn new(order: isize, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self::in_area(order, window, cx, |view, _| &view.scroll)
    }

    /// @brief 초점을 받은 시점의 배치에서 실제로 대상을 담고 있는 스크롤 영역을 선택한다.
    pub(crate) fn in_area(order: isize, window: &mut Window, cx: &mut Context<Workspace>,
        area: for<'a> fn(&'a Workspace, &Window) -> &'a ScrollHandle) -> Self
    {
        let handle = cx.focus_handle().tab_index(order).tab_stop(true);
        Self::observe(handle, window, cx, area)
    }

    /// @brief 입력기 자체의 초점과 탭 순서를 유지하고 화면에 드러나는 위치만 관리한다.
    pub(crate) fn for_input(handle: FocusHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self::observe(handle, window, cx, |view, _| &view.scroll)
    }

    /// @brief 자체 초점을 가진 입력도 창 크기와 작업에 따라 자기 패널 안에서 이동한다.
    pub(super) fn observe(handle: FocusHandle, window: &mut Window, cx: &mut Context<Workspace>,
        area: impl for<'a> Fn(&'a Workspace, &Window) -> &'a ScrollHandle + 'static) -> Self
    {
        let pending = Rc::new(Cell::new(None));
        let request = pending.clone();
        let watch = cx.on_focus(&handle, window, move |view, window, cx|
        {
            request.set(Some(area(view, window).clone()));
            window.on_next_frame(|window, _| window.refresh());
            cx.notify();
        });
        Self { handle, pending, _watch: watch }
    }

    /// @brief 결과 화면의 명령이 끝난 뒤 새 배치로 초점을 전달한다.
    pub(crate) fn handle(&self) -> FocusHandle
    {
        self.handle.clone()
    }

    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.handle.focus(window, cx);
    }

    /// @brief 초점이 이미 있는 단추를 눌렀을 때도 내용이 달라진 다음 배치에서 위치를 다시 맞춘다.
    pub(super) fn focus_after_layout(&self, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.reveal_after_layout(scroll);
        self.focus(window, cx);
    }

    /// @brief 초점이 같은 단추에 남아 있어도 다음 배치에서 함께 열린 설명까지 노출한다.
    pub(crate) fn reveal_after_layout(&self, scroll: &ScrollHandle)
    {
        self.pending.set(Some(scroll.clone()));
    }

    /// @brief Tab, 접근성 명령과 취소 후 초점에 같은 스크롤 기준을 적용한다.
    pub(crate) fn track(&self, element: Stateful<Div>) -> Div
    {
        self.track_element(element, false)
    }

    /// @brief 세로로 쌓인 출력 원본은 안쪽 목록의 선택 행과 그 목록을 담은 본문을 함께 드러낸다.
    pub(crate) fn track_in_panel(&self, element: Stateful<Div>, panel: &ScrollHandle) -> Div
    {
        let pending = self.pending.clone();
        let handle = self.handle.clone();
        let panel = panel.clone();
        div().min_w_0().child(element.track_focus(&self.handle))
            .on_children_prepainted(move |bounds, window, _|
            {
                if let (Some(page), Some(row)) = (pending.take(), bounds.first())
                    && handle.is_focused(window)
                {
                    let area = panel.bounds();
                    adjust(&panel, *row, false, window);
                    if nested_panel(page.bounds(), area)
                    {
                        adjust(&page, area, false, window);
                    }
                }
            })
    }

    /// @brief 긴 결과는 제목 아래의 내용도 보이도록 읽기 시작점을 위에 둔다.
    pub(crate) fn track_section(&self, element: Stateful<Div>) -> Div
    {
        self.track_element(element, true)
    }

    fn track_element(&self, element: Stateful<Div>, align_top: bool) -> Div
    {
        self.track_bounds(element.track_focus(&self.handle), align_top)
    }

    /// @brief 이미 자체 입력 초점을 소유한 자식에 중복 정지점을 만들지 않는다.
    pub(crate) fn track_input(&self, element: impl IntoElement) -> Div
    {
        self.track_bounds(element, false)
    }

    /// @brief 입력 자체의 초점을 유지하고 안내·오류와 바로 아래 미리보기를 함께 노출한다.
    pub(crate) fn track_input_section(&self, element: impl IntoElement) -> Div
    {
        self.track_bounds(element, true)
    }

    fn track_bounds(&self, element: impl IntoElement, align_top: bool) -> Div
    {
        self.track_first_child(div().min_w_0().child(element), align_top)
    }

    /// @brief 대응표와 마지막 그림이 한 화면에 들어가면 함께 드러내고, 넘치면 초점을 받은 그림을 우선한다.
    pub(crate) fn track_trailing_preview(&self, panel: Div) -> Div
    {
        self.track_group(panel, |parts| parts.last())
    }

    /// @brief 한 화면에 들어오면 관련 내용을 함께 보여 주고, 넘치면 조작할 영역을 우선한다.
    pub(super) fn track_group(
        &self, panel: Div, preferred: fn(&[Bounds<Pixels>]) -> Option<&Bounds<Pixels>>,
    ) -> Div
    {
        let pending = self.pending.clone();
        let handle = self.handle.clone();
        panel.on_children_prepainted(move |bounds, window, _|
        {
            if let Some(scroll) = pending.take()
                && handle.is_focused(window)
                && let Some(target) = group_region(&bounds, scroll.bounds().size.height, preferred)
            {
                adjust(&scroll, target, false, window);
            }
        })
    }

    /// @brief 표 전체의 열 배치를 유지하면서 첫 칸의 입력 초점만 화면에 드러낸다.
    pub(crate) fn track_first_child(&self, row: Div, align_top: bool) -> Div
    {
        let pending = self.pending.clone();
        let handle = self.handle.clone();
        row.on_children_prepainted(move |bounds, window, _|
            {
                if let (Some(scroll), Some(target)) = (pending.take(), bounds.first())
                {
                    if handle.is_focused(window)
                    {
                        adjust(&scroll, *target, align_top, window);
                    }
                }
            })
    }
}

/// @brief 왼쪽에 독립된 목록을 탐색할 때는 옆의 도면이나 교환 그림을 이동하지 않는다.
fn nested_panel(page: Bounds<Pixels>, panel: Bounds<Pixels>) -> bool
{
    panel.size.width > px(0.) && panel.left() >= page.left() && panel.right() <= page.right()
}

/// @brief 좌우 또는 상하 배치에서 두 영역과 위아래 여백이 실제 본문에 들어가는지 판정한다.
fn group_region(
    children: &[Bounds<Pixels>], height: Pixels, preferred: fn(&[Bounds<Pixels>]) -> Option<&Bounds<Pixels>>,
) -> Option<Bounds<Pixels>>
{
    let group = children.iter().copied().reduce(|area, child| area.union(&child))?;
    if group.size.height + px(12.) <= height
    {
        return Some(group);
    }
    preferred(children).copied()
}

/// @brief 현재 위치에서 가려진 만큼만 이동하고 이후 사용자의 스크롤은 그대로 둔다.
pub(super) fn reveal(scroll: &ScrollHandle, target: Bounds<Pixels>, window: &mut Window)
{
    adjust(scroll, target, false, window);
}

fn adjust(scroll: &ScrollHandle, target: Bounds<Pixels>, align_top: bool, window: &mut Window)
{
    let viewport = scroll.bounds();
    let top = viewport.top() + px(6.);
    let dy = if align_top
    {
        top - target.top()
    }
    else
    {
        offset_delta(top, viewport.bottom() - px(6.), target.top(), target.bottom())
    };
    if dy != px(0.)
    {
        let mut offset = scroll.offset();
        offset.y += dy;
        scroll.set_offset(offset);
        window.on_next_frame(|window, _| window.refresh());
    }
}

/// @brief 표시 영역보다 긴 대상은 시작 부분부터 읽을 수 있도록 정렬한다.
fn offset_delta(top: Pixels, bottom: Pixels, row_top: Pixels, row_bottom: Pixels) -> Pixels
{
    if row_top < top || row_bottom - row_top > bottom - top
    {
        top - row_top
    }
    else if row_bottom > bottom
    {
        bottom - row_bottom
    }
    else
    {
        px(0.)
    }
}

#[cfg(test)]
mod tests
{
    use super::{Bounds, group_region, nested_panel, offset_delta, px};
    use gpui::{point, size};

    /// @brief 본문 위로 벗어난 원본 목록과 왼쪽에 고정된 목록을 구분한다.
    #[test]
    fn stacked_source_list_reveals_both_the_row_and_the_panel()
    {
        let page = Bounds::new(point(px(210.), px(512.)), size(px(1038.), px(435.)));
        let panel = Bounds::new(point(px(225.), px(527.)), size(px(1008.), px(258.)));
        assert!(nested_panel(page, panel));
        assert_eq!(offset_delta(panel.top(), panel.bottom(), px(816.), px(874.)), px(-89.));
        let above = Bounds::new(point(px(225.), px(-527.)), panel.size);
        assert!(nested_panel(page, above));
        assert!(offset_delta(page.top(), page.bottom(), above.top(), above.bottom()) > px(0.));
        let beside = Bounds::new(point(px(10.), px(512.)), size(px(200.), px(435.)));
        assert!(!nested_panel(page, beside));
    }

    /// @brief 표가 길어질 때 그림까지 화면 아래로 밀려나지 않도록 경계 높이와 양쪽 배치를 비교한다.
    #[test]
    fn reveal_both_regions_only_if_they_fit()
    {
        let preview_region = |parts: &[Bounds<_>], height| group_region(parts, height, |items| items.last());
        let table = Bounds::new(point(px(0.), px(0.)), size(px(600.), px(300.)));
        let below = Bounds::new(point(px(0.), px(320.)), size(px(600.), px(280.)));
        let beside = Bounds::new(point(px(620.), px(0.)), size(px(400.), px(280.)));
        assert_eq!(preview_region(&[table, below], px(612.)), Some(table.union(&below)));
        assert_eq!(preview_region(&[table, below], px(611.)), Some(below));
        assert_eq!(preview_region(&[table, beside], px(312.)), Some(table.union(&beside)));
        assert_eq!(preview_region(&[], px(500.)), None);
    }

    /// @brief Gerber 왕복 때 표시 층 제목과 하부 동박을 함께 드러내고 좁으면 현재 행을 우선한다.
    #[test]
    fn manufacturing_list_keeps_previous_file_and_layer_heading_when_possible()
    {
        let lower = Bounds::new(point(px(241.), px(465.)), size(px(239.), px(42.)));
        let upper = Bounds::new(point(px(241.), px(521.)), size(px(239.), px(42.)));
        let files = [lower, upper];
        let pair = group_region(&files, px(435.), |items| items.last()).unwrap();
        assert_eq!(offset_delta(px(512.), px(947.), pair.top(), pair.bottom()), px(47.));
        assert_eq!(group_region(&files, px(90.), |items| items.last()), Some(upper));
        let mapping = Bounds::new(point(px(597.), px(268.)), size(px(1045.), px(587.)));
        let preview = Bounds::new(point(px(1657.), px(373.)), size(px(608.), px(421.)));
        let group = group_region(&[mapping, preview], px(1156.), |items| items.last()).unwrap();
        assert_eq!(offset_delta(px(338.), px(1494.), group.top(), group.bottom()), px(70.));
    }

    /// @brief 출력 그림에서 접수 기록으로 이동하면 두 단추와 완료 상태를 함께 드러낸다.
    #[test]
    fn receipt_actions_reveal_the_status_above_the_board_or_footprint()
    {
        for y in [125., -4.]
        {
            let status = Bounds::new(point(px(241.), px(y - 57.)), size(px(976.), px(42.)));
            let actions = Bounds::new(point(px(241.), px(y)), size(px(495.), px(58.)));
            let parts = [status, actions];
            let group = group_region(&parts, px(435.), |items| items.last()).unwrap();
            let shift = offset_delta(px(512.), px(947.), group.top(), group.bottom());
            assert_eq!(status.top() + shift, px(512.));
            assert!(actions.bottom() + shift <= px(947.));
            assert_eq!(group_region(&parts, px(100.), |items| items.last()), Some(actions));
        }
    }

    /// @brief 선택한 이벤트와 작업 상태, 경고, 실행 단추를 함께 노출하고 더 좁아지면 선택 행을 우선한다.
    #[test]
    fn focused_event_keeps_status_warning_and_actions_together()
    {
        let section = |y, height| Bounds::new(point(px(241.), px(y)), size(px(976.), px(height)));
        let selected = section(861., 77.);
        let states = section(945., 340.);
        let commands = section(1292., 46.);
        let parts = [selected, states, commands];
        let group = group_region(&parts, px(504.), |items| items.first()).unwrap();
        let dy = offset_delta(px(450.), px(942.), group.top(), group.bottom());
        assert!(selected.top() + dy >= px(450.));
        assert_eq!(commands.bottom() + dy, px(942.));
        assert_eq!(group_region(&parts, px(400.), |items| items.first()), Some(selected));
    }

    /// @brief 144 DPI의 좌우 배치에서 끝점 Y를 편집한 뒤 위로 사라진 탐색 탭을 표시한다.
    #[test]
    fn compact_tab_focus_recovers_both_tabs_above_the_endpoint()
    {
        let top = px(270. + 9.);
        let bottom = px(1314. - 9.);
        let y = px(-86.);
        let height = px(64.);
        let dy = offset_delta(top, bottom, y, y + height);
        assert_eq!(y + dy, top);
        assert_eq!(offset_delta(top, bottom, y + dy, y + height + dy), px(0.));
    }

    /// @brief 세로 배치의 취소 단추가 도크 뒤로 사라지면 끝점 Y와 단추가 함께 보이도록 한다.
    #[test]
    fn property_cancel_reveals_the_action_while_retaining_the_last_coordinate()
    {
        let top = px(444. + 9.);
        let bottom = px(1134. - 9.);
        let dy = offset_delta(top, bottom, px(1139.), px(1185.));
        assert_eq!(dy, px(-60.));
        assert_eq!(px(1185.) + dy, bottom);
        assert_eq!(offset_delta(top, bottom, px(1037.) + dy, px(1124.) + dy), px(0.));
    }

    /// @brief 잘린 검색 입력과 직전에 적용한 조건이 함께 드러나도록 여백까지 복원한다.
    #[test]
    fn event_query_reveals_the_edited_text_and_applied_condition()
    {
        let dy = offset_delta(px(450.), px(942.), px(417.), px(626.));
        assert_eq!(dy, px(33.));
        assert!(px(626.) + dy <= px(942.));
    }

    /// @brief 작업 이벤트가 한 줄만 넘쳐도 제목 대신 가운데 조회 단추를 먼저 보여 준다.
    #[test]
    fn job_history_keeps_actions_in_view_when_too_tall()
    {
        let status = Bounds::new(point(px(0.), px(40.)), size(px(640.), px(80.)));
        let actions = Bounds::new(point(px(0.), px(128.)), size(px(640.), px(32.)));
        let events = Bounds::new(point(px(0.), px(168.)), size(px(640.), px(200.)));
        let parts = [status, actions, events];
        assert_eq!(group_region(&parts, px(340.), |items| items.get(1)), Some(status.union(&events)));
        assert_eq!(group_region(&parts, px(339.), |items| items.get(1)), Some(actions));
        assert_eq!(group_region(&[], px(340.), |items| items.get(1)), None);
    }

    /// @brief 위와 아래로 벗어난 행의 방향과 이미 보이는 행의 고정 위치를 검사한다.
    #[test]
    fn reveal_only_clipped_rows()
    {
        let delta = |start, end| offset_delta(px(30.), px(240.), px(start), px(end));
        assert_eq!(delta(20., 50.), px(10.));
        assert_eq!(delta(221., 251.), px(-11.));
        assert_eq!(delta(30., 60.), px(0.));
        assert_eq!(delta(210., 240.), px(0.));
    }

    /// @brief 도체 이름 변경에 진입하거나 취소로 복귀하면 단추와 원래 선택이 도크 위에 남는다.
    #[test]
    fn conductor_rename_and_return_keep_the_selection_in_view()
    {
        // 144 DPI에서 작업 영역의 양 끝에 두는 여백은 화면 기준 9픽셀이다.
        let top = px(385. + 9.);
        let bottom = px(889. - 9.);
        let delta = offset_delta(top, bottom, px(1071.), px(1118.));
        assert_eq!(delta, px(-238.));
        assert!(px(909.) + delta >= top && px(1002.) + delta <= bottom);
        assert_eq!(offset_delta(top, bottom, px(1071.) + delta, px(1118.) + delta), px(0.));
    }

    /// @brief 도크가 커져 버튼보다 좁아진 영역에서도 시작 위치가 위아래로 흔들리지 않는다.
    #[test]
    fn tall_target_keeps_its_top_visible()
    {
        let delta = |start| offset_delta(px(20.), px(45.), px(start), px(start + 35.));
        assert_eq!(delta(33.), px(-13.));
        assert_eq!(delta(20.), px(0.));
        assert_eq!(delta(9.), px(11.));
    }
}
