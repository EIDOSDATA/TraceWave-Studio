//! @brief 탭 선택, 화살표 이동과 보조 기술의 실행을 같은 설계 패널에 연결한다.

use super::{CompactDesign, Pane, SidePanel, Workspace};
use crate::workspace::control_frame_base;
use gpui::{AccessibleAction, Context, Div, FontWeight, KeyDownEvent, Role, Stateful, Window, div, prelude::*, px, rgb};
use uuid::Uuid;

/// @brief 도면과 함께 계속 보이는 두 탭에만 같은 접근성 경로를 부여한다.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct TabVisit
{
    generation: Uuid,
    editing: bool,
}

impl TabVisit
{
    /// @brief 양쪽 패널, 별도 작업이나 확인창을 거쳐 다시 나타난 탭에서는 이전 명령을 만료한다.
    pub(super) fn update(&mut self, was_visible: bool, editing: bool)
    {
        if !was_visible || self.editing != editing || self.generation.is_nil()
        {
            self.generation = Uuid::new_v4();
            self.editing = editing;
        }
    }

    /// @brief 공개 탭 이름과 자동화 ID, 키보드 초점은 유지하고 부모 경로만 바꾼다.
    pub(super) fn id(self) -> String
    {
        format!("compact-design-tabs-{}", self.generation)
    }

    /// @brief 탐색을 보느라 입력란이 가려졌을 때 편집 화면으로 돌아갈 위치를 알린다.
    pub(super) fn properties_title(self, panel: SidePanel) -> &'static str
    {
        if self.editing && panel == SidePanel::Navigation
        {
            return "속성 편집 중";
        }
        "속성"
    }
}

impl SidePanel
{
    /// @brief 두 탭 사이의 좌우·처음·끝 이동을 키보드 순서대로 해석한다.
    pub(super) fn destination(self, key: &str, modified: bool) -> Option<Self>
    {
        if modified
        {
            return None;
        }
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
    /// @brief 두 탭의 초점 핸들이 모두 직전 프레임의 화면에 있었는지 확인한다.
    fn tabs_visible(&self, window: &Window) -> bool
    {
        self.tabs.as_ref().is_some_and(|targets| targets.iter().all(|tab| tab.handle().is_rendered(window)))
    }

    /// @brief 보조 패널의 도구와 탭 높이를 분리하고 현재 탭을 밑줄과 선택 상태로 표시한다.
    pub(super) fn tabs(&mut self, editing: bool, window: &Window, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let was_visible = self.tabs_visible(window);
        self.tab_visit.update(was_visible, editing);
        let visit = self.tab_visit;
        let mut tabs = div().id(visit.id()).accessibility_id("compact-design-tabs")
            .role(Role::TabList).aria_label("2D 편집 탐색과 속성")
            .w_full().min_w_0().flex().gap_1().px_1().bg(rgb(0xf5f8fc))
            .border_b_1().border_color(rgb(0xd5deea));
        for ((panel, id, title, index), focus) in [
            (SidePanel::Navigation, "compact-design-navigate", "탐색", 28),
            (SidePanel::Properties, "compact-design-properties", visit.properties_title(self.panel), 29),
        ].into_iter().zip(self.tabs.iter().flatten())
        {
            let selected = panel == self.panel;
            let activate = cx.listener(move |view, _: &(), window, cx|
            {
                view.select_compact_panel(visit, panel, window, cx);
            });
            // 두 탭 모두 직접 선택할 수 있지만 Tab 이동은 현재 패널에서 한 번만 멈춘다.
            let handle = focus.handle().tab_stop(selected);
            let button = control_frame_base(id, title, index).role(Role::Tab).track_focus(&handle)
                .aria_selected(selected).min_w_0().w_full().rounded(px(0.)).text_center().text_sm()
                .border_b_2().border_color(rgb(0xf5f8fc)).text_color(rgb(0x20344c)).py_2()
                .when(selected, |tab| tab.bg(rgb(0xffffff)).border_color(rgb(0x1464ce))
                    .font_weight(FontWeight::SEMIBOLD).text_color(rgb(0x1157b3)))
                .hover(|style| style.bg(rgb(0xe8f1fc)))
                .focus(|style| style.bg(rgb(0xdceaf9)).border_color(rgb(0x10488f)))
                .child(title)
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    view.select_compact_panel(visit, panel, window, cx);
                }))
                .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
                .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
                {
                    if let Some(target) = panel.destination(&event.keystroke.key, event.keystroke.modifiers.modified())
                        && view.select_compact_panel(visit, target, window, cx)
                    {
                        cx.stop_propagation();
                    }
                }));
            // 끝점에서 탭으로 초점만 옮겨도 선택하기 전에 탭을 작업 영역으로 되돌린다.
            tabs = tabs.child(focus.track_input(button).flex_1());
        }
        tabs
    }
}

impl Workspace
{
    /// @brief 좁은 창의 패널 전환은 도면 드래그만 종료하고 입력 엔터티와 현재 선택을 유지한다.
    fn select_compact_panel(&mut self, visit: TabVisit, panel: SidePanel, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        let design = &self.compact_design;
        if self.pane != Pane::Design || self.has_input_review() || self.board_focus.active
            || !design.active || visit != design.tab_visit || visit.editing != self.design_is_editing()
            || !design.tabs_visible(window)
        {
            return false;
        }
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
        true
    }
}
