//! @brief 작은 편집 창의 탐색·속성 탭과 도면을 창 크기와 글자 설정에 맞춰 배치한다.

mod reveal;
mod tabs;

#[cfg(test)]
mod tests;

use gpui::{AnyElement, Context, Div, FocusHandle, Pixels, Role, ScrollAnchor, Size, Stateful, Window, div, prelude::*, px, rgb};

use super::{Pane, Workspace};
pub(super) use reveal::tracked_input;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum SidePanel
{
    #[default]
    Navigation,
    Properties,
}

#[derive(Default)]
pub(super) struct CompactDesign
{
    active: bool,
    panel: SidePanel,
    tabs: Option<[FocusHandle; 2]>,
    tab_visit: tabs::TabVisit,
    stacked: bool,
    reveal_sidebar: bool,
    sidebar: Option<ScrollAnchor>,
    fields: reveal::FocusedField,
}

/// @brief 도면과 한쪽 패널을 온전히 표시하지 못할 때만 위아래로 전환한다.
pub(super) fn stacked_width(width: Pixels) -> bool
{
    width < px(670.)
}

/// @brief 1366 DIP에서 일반 글자 배치는 약 249 DIP를 쓰고 큰 글자에는 더 넓은 입력 폭을 확보한다.
fn sidebar_width(width: Pixels, large: bool) -> Pixels
{
    if large
    {
        (width * 0.225).clamp(px(278.), px(332.))
    }
    else
    {
        (width * 0.182).clamp(px(232.), px(278.))
    }
}

/// @brief 작은 창에 들어갈 때와 양쪽 패널로 돌아갈 때 서로 다른 경계를 적용한다.
fn compact_width(width: Pixels, active: bool) -> bool
{
    let threshold = if active
    {
        1490.
    }
    else
    {
        1440.
    };
    width < px(threshold)
}

impl CompactDesign
{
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

    /// @brief 편집을 시작하면 작은 창의 속성 탭을 표시한다.
    pub(super) fn edit_properties(&mut self)
    {
        self.show_properties();
        self.reveal_sidebar = true;
    }
}

impl Workspace
{
    /// @brief 창을 줄일 때 편집 중인 필드를 숨기지 않고 사라지는 탭의 초점만 설계로 옮긴다.
    pub(super) fn update_design_layout(&mut self, width: Pixels, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        let design = &mut self.compact_design;
        design.fields.forget_blurred(window);
        let previous = design.active;
        design.active = compact_width(width, previous);
        if design.active
        {
            design.tabs.get_or_insert_with(|| [28, 29].map(|index| cx.focus_handle().tab_index(index).tab_stop(true)));
            if !previous && design.fields.is_focused(window)
            {
                design.show_properties();
            }
        }
        else if previous && self.pane == Pane::Design && design.tabs.iter().flatten().any(|tab| tab.is_focused(window))
        {
            if let Some(focus) = &self.design_tab_focus
            {
                focus.focus(window, cx);
            }
        }
        design.active
    }

    /// @brief 작은 창에서는 선택한 탭 하나만 표시하고 세로 배치에서는 도면 아래로 같은 탭을 옮긴다.
    pub(super) fn compact_board(&mut self, viewport: Size<Pixels>, detail: AnyElement, window: &mut Window,
        cx: &mut Context<Self>) -> Stateful<Div>
    {
        let stacked = stacked_width(viewport.width);
        let has_editor = self.design_is_editing();
        let editing = has_editor && self.compact_design.panel == SidePanel::Properties;
        let reveal = std::mem::take(&mut self.compact_design.reveal_sidebar);
        let entered_stack = stacked && !self.compact_design.stacked;
        self.compact_design.stacked = stacked;
        let tabs = self.compact_design.tabs(has_editor, window, cx);
        let anchor = self.compact_design.sidebar.get_or_insert_with(|| ScrollAnchor::for_handle(self.scroll.clone())).clone();
        if stacked && (reveal || entered_stack && editing)
        {
            let visit = self.compact_design.tab_visit;
            let anchor = anchor.clone();
            cx.on_next_frame(window, move |view, window, cx|
            {
                if view.pane == Pane::Design && view.compact_design.active && view.compact_design.stacked
                    && view.compact_design.tab_visit == visit && !view.has_input_review()
                    && !view.compact_design.fields.is_focused(window)
                {
                    anchor.scroll_to(window, cx);
                    window.on_next_frame(|window, _| window.refresh());
                }
            });
        }
        let navigation = self.compact_design.panel == SidePanel::Navigation;
        let inspection = self.inspection_scroll(viewport.width).filter(|_| !navigation);
        let large = crate::preferences::current(cx).larger_controls;
        let width = sidebar_width(viewport.width, large);
        let sidebar = div().id("compact-design-sidebar").accessibility_id("compact-design-sidebar")
            .role(Role::Group).aria_label("설계 보조 패널").anchor_scroll(Some(anchor))
            .min_w_0().flex().flex_col().border_1().border_color(rgb(0xd5deea)).bg(rgb(0xffffff))
            .when(stacked, |panel| panel.w_full())
            .when(!stacked, |panel| panel.w(width).flex_none())
            .when_some(inspection, super::port_view::panel::inspector)
            .child(tabs)
            .child(if navigation
            {
                div().id("compact-navigation-panel").accessibility_id("compact-navigation-panel")
                    .role(Role::TabPanel).aria_label("탐색").min_w_0().flex().flex_col().gap_2().p_2()
                    .child(self.design_navigation(cx))
                    .when(!self.design_is_editing(), |panel| panel.child(self.select_next_shape("compact-select-conductor", cx)))
            }
            else
            {
                div().id("compact-properties-panel").accessibility_id("compact-properties-panel")
                    .role(Role::TabPanel).aria_label("속성").min_w_0().flex().flex_col().gap_2().p_2()
                    .when(!self.design_is_editing() && self.port_view.is_none(), |panel| panel.child(self.design_selection(true, cx)))
                    .child(detail)
            });
        let height = if stacked
        {
            (viewport.height - px(600.)).clamp(px(180.), px(300.))
        }
        else
        {
            (viewport.height - px(490.)).clamp(px(210.), px(620.))
        };
        let drawing = div().flex_1().min_w_0().child(self.board_panel(height, window, cx));
        let arrangement = if stacked
        {
            "세로"
        }
        else
        {
            "좌우"
        };
        let layout = div().id("compact-design-layout").accessibility_id("compact-design-layout")
            .role(Role::Group).aria_label(format!("작은 창의 2D 편집 · {arrangement} 배치"))
            .w_full().min_w_0().flex().gap_2().items_start();
        let layout = layout.when(inspection.is_some(), |row| row.flex_1().min_h(px(280.)).items_stretch());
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
