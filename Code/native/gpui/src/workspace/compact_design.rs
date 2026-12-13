//! @brief 작은 편집 창에서 탐색과 속성의 배치, 선택 상태와 키보드 초점을 관리한다.

use gpui::{AnyElement, Context, Div, FocusHandle, KeyDownEvent, Pixels, Role, ScrollAnchor, Size, Stateful, Window, div, prelude::*, px, relative, rgb};

use super::{Workspace, control};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum SidePanel
{
    #[default]
    Navigation,
    Properties,
}

impl SidePanel
{
    fn other(self) -> Self
    {
        match self
        {
            Self::Navigation => Self::Properties,
            Self::Properties => Self::Navigation,
        }
    }
}

#[derive(Default)]
pub(super) struct CompactDesign
{
    active: bool,
    panel: SidePanel,
    tabs: Option<[FocusHandle; 2]>,
    stacked: bool,
    reveal_sidebar: bool,
    sidebar: Option<ScrollAnchor>,
}

pub(super) fn stacked_width(width: Pixels) -> bool
{
    width < px(670.)
}

impl CompactDesign
{
    /// @brief 경계 근처에서 폭이 소폭 바뀌어도 편집 배치를 유지한다.
    pub(super) fn update(&mut self, width: Pixels, cx: &mut Context<Workspace>) -> bool
    {
        self.active = compact_width(width, self.active);
        if self.active
        {
            self.tabs.get_or_insert_with(|| [28, 29].map(|index| cx.focus_handle().tab_index(index).tab_stop(true)));
        }
        self.active
    }

    /// @brief 편집을 열거나 캔버스에서 도형을 선택하면 속성 탭을 표시한다.
    pub(super) fn show_properties(&mut self)
    {
        self.panel = SidePanel::Properties;
    }

    /// @brief 이름 편집을 취소하면 진입했던 탐색 탭과 스크롤 위치를 다시 사용한다.
    pub(super) fn restore_navigation(&mut self)
    {
        self.panel = SidePanel::Navigation;
        self.reveal_sidebar = false;
    }

    /// @brief 편집 입력이 열린 경우에는 배치가 좁아지면 속성 영역을 화면에 표시한다.
    pub(super) fn edit_properties(&mut self)
    {
        self.show_properties();
        self.reveal_sidebar = true;
    }

    fn tabs(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let mut tabs = div().id("compact-design-tabs").accessibility_id("compact-design-tabs")
            .role(Role::TabList).aria_label("2D 편집 탐색과 속성").flex().flex_wrap().gap_2();
        for ((panel, id, title, index), focus) in [
            (SidePanel::Navigation,"compact-design-navigate","탐색",28),
            (SidePanel::Properties,"compact-design-properties","속성",29),
        ].into_iter().zip(self.tabs.iter().flatten())
        {
            let selected = panel == self.panel;
            tabs = tabs.child(control(id,title,index).role(Role::Tab).track_focus(focus)
                .aria_selected(selected).when(selected, |tab| tab.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |view, _, window, cx| view.select_compact_panel(panel,window,cx)))
                .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                    let target = match event.keystroke.key.as_str()
                    {
                        "left" | "right" => panel.other(),
                        "home" => SidePanel::Navigation,
                        "end" => SidePanel::Properties,
                        _ => return,
                    };
                    view.select_compact_panel(target,window,cx);
                    cx.stop_propagation();
                })));
        }
        tabs
    }
}

impl Workspace
{
    fn select_compact_panel(&mut self, panel: SidePanel, window: &mut Window, cx: &mut Context<Self>)
    {
        self.cancel_board_drag(cx);
        self.compact_design.panel = panel;
        self.compact_design.reveal_sidebar = true;
        if let Some([navigation, properties]) = &self.compact_design.tabs
        {
            match panel
            {
                SidePanel::Navigation => navigation.focus(window,cx),
                SidePanel::Properties => properties.focus(window,cx),
            }
        }
        cx.notify();
    }

    /// @brief 작은 창에서는 2D 캔버스 옆에 한 탭만 보여 주고 더 좁으면 위아래에 배치한다.
    pub(super) fn compact_board(&mut self, viewport: Size<Pixels>, detail: AnyElement, window: &mut Window,
        cx: &mut Context<Self>) -> Stateful<Div>
    {
        let stacked = stacked_width(viewport.width);
        let editing = self.design_is_editing() && self.compact_design.panel == SidePanel::Properties;
        let reveal = std::mem::take(&mut self.compact_design.reveal_sidebar);
        let entered_stack = stacked && !self.compact_design.stacked;
        self.compact_design.stacked = stacked;
        let anchor = self.compact_design.sidebar.get_or_insert_with(|| ScrollAnchor::for_handle(self.scroll.clone())).clone();
        if stacked && (reveal || entered_stack && editing)
        {
            cx.on_next_frame(window, {
                let anchor = anchor.clone();
                move |_, window, cx| {
                    anchor.scroll_to(window,cx);
                    window.on_next_frame(|window,_| window.refresh());
                }
            });
        }
        let tabs = self.compact_design.tabs(cx);
        let navigation = self.compact_design.panel == SidePanel::Navigation;
        let sidebar = div().id("compact-design-sidebar").anchor_scroll(Some(anchor)).min_w_0().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
            .when(stacked, |panel| panel.w_full())
            .when(!stacked, |panel| panel.w(relative(0.32)).max_w(px(340.)).flex_none())
            .child(tabs)
            .child(if navigation
            {
                div().id("compact-navigation-panel").accessibility_id("compact-navigation-panel")
                    .role(Role::TabPanel).aria_label("탐색").flex().flex_col().gap_2()
                    .child(self.design_navigation(cx))
                    .when(!self.design_is_editing(), |panel| panel.child(self.select_next_shape("compact-select-conductor",cx)))
            }
            else
            {
                div().id("compact-properties-panel").accessibility_id("compact-properties-panel")
                    .role(Role::TabPanel).aria_label("속성").min_w_0().flex().flex_col().gap_2()
                    .when(!self.design_is_editing() && self.port_view.is_none(), |panel| panel.child(self.design_selection(true, cx)))
                    .child(detail)
            });
        let height = (viewport.height - px(600.)).clamp(px(180.),px(300.));
        let drawing = div().flex_1().min_w_0().child(self.board_panel(height, cx));
        let layout = div().id("compact-design-layout").accessibility_id("compact-design-layout")
            .role(Role::Group).aria_label("작은 창의 2D 편집").w_full().flex().gap_3().items_start();
        if stacked
        {
            layout.flex_col().child(drawing.flex_none().w_full()).child(sidebar)
        }
        else
        {
            layout.when(crate::preferences::layout(cx).design_reversed, |row| row.flex_row_reverse())
                .child(sidebar).child(drawing)
        }
    }
}

/// @brief 작은 창에 들어갈 때와 양쪽 패널로 돌아갈 때 서로 다른 경계를 적용한다.
fn compact_width(width: Pixels, active: bool) -> bool
{
    let threshold = if active { 1490. } else { 1440. };
    width < px(threshold)
}

#[cfg(test)]
mod tests
{
    use super::{compact_width, px, stacked_width};

    /// @brief 창의 테두리를 오갈 때 탭과 양쪽 패널의 반복 교체를 막는다.
    #[test]
    fn resizing_keeps_the_current_layout_inside_the_transition_band()
    {
        let mut compact = false;
        for (width, expected) in [(1640., false), (1440., false), (1439., true),
            (1440., true), (1489., true), (1490., false), (1450., false), (1366., true)]
        {
            compact = compact_width(px(width), compact);
            assert_eq!(compact, expected, "창 너비 {width}");
        }
        assert!(stacked_width(px(669.)));
        assert!(!stacked_width(px(670.)));
    }
}
