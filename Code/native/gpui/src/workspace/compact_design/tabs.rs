//! @brief 탭 선택, 화살표 이동과 보조 기술의 실행을 같은 설계 패널에 연결한다.

use super::{CompactDesign, SidePanel, Workspace};
use crate::workspace::control_frame_base;
use gpui::{AccessibleAction, Context, Div, FontWeight, KeyDownEvent, Role, Stateful, Window, div, prelude::*, px, rgb};

impl SidePanel
{
    /// @brief 두 탭 사이의 좌우·처음·끝 이동을 키보드 순서대로 해석한다.
    pub(super) fn destination(self, key: &str) -> Option<Self>
    {
        match key
        {
            "left" | "right" => Some(match self
            {
                Self::Navigation => Self::Properties,
                Self::Properties => Self::Navigation,
            }),
            "home" => Some(Self::Navigation),
            "end" => Some(Self::Properties),
            _ => None,
        }
    }
}

impl CompactDesign
{
    /// @brief 보조 패널의 도구와 탭 높이를 분리하고 현재 탭을 밑줄과 선택 상태로 표시한다.
    pub(super) fn tabs(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let mut tabs = div().id("compact-design-tabs").accessibility_id("compact-design-tabs")
            .role(Role::TabList).aria_label("2D 편집 탐색과 속성")
            .w_full().min_w_0().flex().gap_1().px_1().bg(rgb(0xf5f8fc))
            .border_b_1().border_color(rgb(0xd5deea));
        for ((panel, id, title, index), focus) in [
            (SidePanel::Navigation, "compact-design-navigate", "탐색", 28),
            (SidePanel::Properties, "compact-design-properties", "속성", 29),
        ].into_iter().zip(self.tabs.iter().flatten())
        {
            let selected = panel == self.panel;
            let activate = cx.listener(move |view, _: &(), window, cx| view.select_compact_panel(panel, window, cx));
            tabs = tabs.child(control_frame_base(id, title, index).role(Role::Tab).track_focus(focus)
                .aria_selected(selected).min_w_0().flex_1().rounded(px(0.)).text_center().text_sm()
                .border_b_2().border_color(rgb(0xf5f8fc)).text_color(rgb(0x20344c)).py_2()
                .when(selected, |tab| tab.bg(rgb(0xffffff)).border_color(rgb(0x1464ce))
                    .font_weight(FontWeight::SEMIBOLD).text_color(rgb(0x1157b3)))
                .hover(|style| style.bg(rgb(0xe8f1fc)))
                .focus(|style| style.bg(rgb(0xdceaf9)).border_color(rgb(0x10488f)))
                .child(title)
                .on_click(cx.listener(move |view, _, window, cx| view.select_compact_panel(panel, window, cx)))
                .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
                .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
                {
                    if let Some(target) = panel.destination(&event.keystroke.key)
                    {
                        view.select_compact_panel(target, window, cx);
                        cx.stop_propagation();
                    }
                })));
        }
        tabs
    }
}

impl Workspace
{
    /// @brief 좁은 창의 패널 전환은 도면 드래그만 종료하고 입력 엔터티와 현재 선택을 유지한다.
    fn select_compact_panel(&mut self, panel: SidePanel, window: &mut Window, cx: &mut Context<Self>)
    {
        self.cancel_board_drag(cx);
        self.compact_design.panel = panel;
        self.compact_design.reveal_sidebar = true;
        if let Some([navigation, properties]) = &self.compact_design.tabs
        {
            match panel
            {
                SidePanel::Navigation => navigation.focus(window, cx),
                SidePanel::Properties => properties.focus(window, cx),
            }
        }
        cx.notify();
    }
}
