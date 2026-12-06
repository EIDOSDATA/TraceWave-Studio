//! @brief 작은 편집 창에서 탐색과 속성의 배치, 선택 상태와 키보드 초점을 관리한다.

use gpui::{AnyElement, Context, Div, FocusHandle, KeyDownEvent, Pixels, Role, ScrollAnchor, Size, Stateful, Window, div, prelude::*, px, relative, rgb};

use super::{Workspace, control, label};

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
        self.active = if self.active { width < px(1490.) } else { width < px(1440.) };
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
                    .when(self.geometry_properties.is_none() && (self.drawing.has_board() || !self.drawing.layers.is_empty()), |panel| {
                        panel.child(self.layer_panel(false,cx))
                    })
                    .when(!self.design_is_editing(), |panel| panel.child(self.select_next_shape("compact-select-conductor",cx)))
            }
            else
            {
                div().id("compact-properties-panel").accessibility_id("compact-properties-panel")
                    .role(Role::TabPanel).aria_label("속성").min_w_0().flex().flex_col().gap_2()
                    .when(!self.design_is_editing(), |panel| {
                        let name = self.selected.map_or_else(|| "선택한 도형 없음".to_owned(), |id| {
                            self.drawing.name(id).map_or_else(|| id.to_string(), str::to_owned)
                        });
                        panel.child(label("compact-property-selection",name)).children(self.geometry_property_button(cx))
                    })
                    .child(detail)
            });
        let height = (viewport.height - px(600.)).clamp(px(180.),px(300.));
        let drawing = div().flex_1().min_w_0().child(self.board_panel(Some(height),cx));
        let layout = div().id("compact-design-layout").accessibility_id("compact-design-layout")
            .role(Role::Group).aria_label("작은 창의 2D 편집").w_full().flex().gap_3().items_start();
        if stacked
        {
            layout.flex_col().child(drawing.flex_none().w_full()).child(sidebar)
        }
        else
        {
            layout.child(sidebar).child(drawing)
        }
    }
}
