//! @brief 프로젝트 탐색과 선택 속성을 하나의 2D 도면에 연결한다.

use gpui::{AnyElement, Context, Div, FontWeight, Pixels, Role, Size, Stateful, Window, div, prelude::*, px, rgb};
use crate::preferences::{ShortcutCommand, current};
use uuid::Uuid;

use super::{Workspace, control_frame_base, label, section_title};

mod rows;
pub(super) use rows::EntityRows;

const PAGE_SIZE: usize = 6;
const INK: u32 = 0x20344c;
const DIVIDER: u32 = 0xd5deea;
const ACCENT: u32 = 0x1464ce;

/// @brief 선택된 도형이 포함된 한 쪽만 구성하고 앞뒤 쪽으로 이동할 도형을 찾는다.
fn entity_page(entities: impl Iterator<Item = Uuid> + Clone, selected: Option<Uuid>) -> (usize, Vec<Uuid>, Option<Uuid>, Option<Uuid>)
{
    let position = selected.and_then(|id| entities.clone().position(|item| item == id)).unwrap_or(0);
    let first = position / PAGE_SIZE * PAGE_SIZE;
    let previous = first.checked_sub(PAGE_SIZE).and_then(|index| entities.clone().nth(index));
    let mut page = entities.skip(first);
    let rows = page.by_ref().take(PAGE_SIZE).collect();
    (first, rows, previous, page.next())
}

/// @brief 양쪽 영역을 보조 기술에서 독립적으로 찾을 수 있게 한다.
fn side(id: &'static str, title: &'static str, width: Pixels) -> Stateful<Div>
{
    div().id(id).accessibility_id(id).role(Role::Group).aria_label(title)
        .w(width).min_w_0().flex_none().flex().flex_col().gap_2().p_2()
        .border_1().border_color(rgb(DIVIDER)).bg(rgb(0xffffff)).text_color(rgb(INK))
}

/// @brief 영역 제목과 도형 목록의 구분선을 좁은 창에서도 같은 높이로 유지한다.
fn panel_heading(title: &'static str) -> Stateful<Div>
{
    section_title(title).flex().items_center().h(px(28.)).px_2()
        .text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(INK))
        .bg(rgb(0xf1f5fa)).border_b_1().border_color(rgb(DIVIDER))
}

/// @brief 기존 명령의 이름, 실행 처리, 마우스 강조와 초점 테두리를 그대로 사용한다.
fn tree_row(button: Stateful<Div>, icon: Div, last: bool) -> Stateful<Div>
{
    let stem = if last
    {
        px(13.)
    }
    else
    {
        px(26.)
    };
    button.relative().w_full().h(px(26.)).flex().items_center().pl(px(42.)).pr(px(4.)).py(px(0.))
        .text_size(px(13.)).line_height(px(18.)).text_color(rgb(INK))
        .border_color(rgb(0xffffff)).bg(rgb(0xffffff))
        .child(div().absolute().left(px(9.)).top(px(-1.)).w(px(1.)).h(stem).bg(rgb(DIVIDER)))
        .child(div().absolute().left(px(9.)).top(px(12.)).w(px(8.)).h(px(1.)).bg(rgb(DIVIDER)))
        .child(div().absolute().left(px(21.)).top(px(5.)).size(px(14.))
            .flex().items_center().justify_center().child(icon))
}

/// @brief 사용 중인 글꼴에 특수 문자가 없어도 물리 설정의 기호가 보이도록 한다.
fn stack_icon() -> Div
{
    div().flex().flex_col().gap(px(2.)).children([ACCENT, 0x7893b0, ACCENT].map(|color|
    {
        div().w(px(13.)).h(px(2.)).bg(rgb(color))
    }))
}

/// @brief 도체층, 시나리오, 설치 위치와 외부 물체의 윤곽에 공통 선 색을 쓴다.
fn outline() -> Div
{
    div().flex().items_center().justify_center().size(px(12.)).border_1().border_color(rgb(ACCENT))
}

impl Workspace
{
    /// @brief 고정 작업 표시줄 아래의 설계 명령과 선택적인 키보드 안내만 건너뛴다.
    pub(super) fn scroll_to_design(&self, cx: &Context<Self>)
    {
        let index = 1 + usize::from(current(cx).keyboard_hints);
        self.scroll.scroll_to_top_of_item(index);
    }

    /// @brief 도형 목록과 도면이 같은 선택을 참조하도록 임시 드래그와 검사 위치만 해제한다.
    fn select_design_entity(&mut self, id: Uuid, cx: &mut Context<Self>)
    {
        if self.design_is_editing() || !self.drawing.has_entity(id) || !self.drawing.shows_entity(id, &self.visibility)
        {
            return;
        }
        self.cancel_board_drag(cx);
        self.board_edit.clear_checked_location();
        self.selected = Some(id);
        self.compact_design.show_properties();
        cx.notify();
    }

    /// @brief 이름이 중복되는 도형도 번호와 고유 식별자로 구분한다.
    fn entity_button(&self, key: String, name: String, id: Uuid, cx: &mut Context<Self>) -> Stateful<Div>
    {
        let active = self.selected == Some(id);
        let state = if active { "선택됨 · " } else { "" };
        control_frame_base(key, format!("{state}{name} · {id}"), 30)
            .border_1().border_color(rgb(0xffffff)).py(px(2.)).text_size(px(13.)).line_height(px(18.))
            .hover(|style| style.bg(rgb(0xe7effb)))
            .focus(|style| style.border_color(rgb(ACCENT)))
            .when(active, |row| row.bg(rgb(0xdceaf8)).text_color(rgb(0x0a4980)).font_weight(FontWeight::SEMIBOLD))
            .child(div().truncate().child(name))
            .on_click(cx.listener(move |view, _, _, cx| view.select_design_entity(id, cx)))
    }

    /// @brief 프로젝트의 하위 명령을 들여쓰고 각 명령의 전체 행을 누를 수 있게 한다.
    fn physical_tree(&self, cx: &mut Context<Self>) -> Div
    {
        let opening = outline().rounded(px(2.)).child(div().size(px(4.)).bg(rgb(ACCENT)));
        let scenario = outline().rounded_full().child(div().size(px(6.)).rounded_full().bg(rgb(ACCENT)));
        let location = div().w(px(14.)).h(px(12.)).flex().justify_center().border_b_2()
            .border_color(rgb(ACCENT)).child(outline().w(px(8.)).h(px(8.)));
        let part = outline().rounded(px(2.)).bg(rgb(0xdceaf8));
        div().flex().flex_col().min_w_0()
            .child(tree_row(self.stack_editor_button(cx), stack_icon(), false))
            .child(tree_row(self.surface_editor_button(cx), opening, false))
            .child(tree_row(self.scenario_editor_button(cx), scenario, false))
            .child(tree_row(self.installation_editor_button(cx), location, false))
            .child(tree_row(self.part_editor_button(cx), part, true))
    }

    /// @brief 양쪽 패널과 좁은 창의 탐색 탭에서 같은 레이어와 도형 목록을 표시한다.
    pub(super) fn design_navigation(&self, cx: &mut Context<Self>) -> Div
    {
        let project = div().flex().items_center().gap_2().px(px(3.)).min_w_0()
            .child(div().flex_none().flex().flex_col()
                .child(div().w(px(7.)).h(px(2.)).bg(rgb(ACCENT)))
                .child(div().w(px(14.)).h(px(10.)).border_1().border_color(rgb(ACCENT)).bg(rgb(0xdceaf8))))
            .child(label("design-project-title", self.title.to_string()).min_w_0()
                .text_size(px(13.)).text_color(rgb(INK)).font_weight(FontWeight::SEMIBOLD));
        let navigation = div().flex().flex_col().gap(px(5.)).min_w_0()
            .child(panel_heading("프로젝트"))
            .child(project)
            .when(!self.design_is_editing() && self.project.head() == self.project.saved_revision(),
                |panel| panel.child(self.physical_tree(cx)))
            .when(self.geometry_properties.is_none() && self.object_name.is_none()
                && (self.drawing.has_board() || !self.drawing.layers.is_empty()),
                |panel| panel.child(div().border_t_1().border_color(rgb(DIVIDER)).pt_1().child(self.layer_panel(cx))));
        if self.design_is_editing() && self.object_name.is_none()
        {
            return navigation;
        }
        let entities = self.drawing.visible_entities(&self.visibility);
        let (start, rows, previous, next) = entity_page(entities, self.selected);
        if self.object_name.is_some()
        {
            return navigation.child(panel_heading("도형")).children(rows.into_iter().enumerate().map(|(index, id)|
            {
                let name = self.drawing.name(id).unwrap_or("이름 없는 도형");
                label(format!("design-read-only-{id}"), format!("{:02}   {name}", start + index + 1))
                    .text_size(px(13.)).px_2().py(px(2.)).when(self.selected == Some(id), |row| row.bg(rgb(0xdceaf8)).text_color(rgb(0x0a4980)))
            }));
        }
        let shortcut = ShortcutCommand::Rename.shortcut(current(cx).shortcuts);
        let list = div().id("design-entities").accessibility_id("design-entities")
            .role(Role::Group).aria_label("표시 중인 도형").min_w_0().flex().flex_col().gap_1()
            .when(rows.is_empty(), |panel| panel.child(label("design-entities-empty", "표시할 도형 없음".to_owned())))
            .when(!rows.is_empty() && self.project.head() == self.project.saved_revision(),
                |panel| panel.child(label("design-rename-shortcut", format!("{shortcut}  이름 바꾸기")).px_2().text_xs()))
            .child(self.entity_rows(start, rows, cx))
            .child(div().flex().flex_wrap().gap_1()
                .when_some(previous, |row, id| row.child(self.entity_button(
                    "design-previous-page".into(), "이전 쪽 첫 도형".into(), id, cx)))
                .when_some(next, |row, id| row.child(self.entity_button(
                    "design-next-page".into(), "다음 쪽 첫 도형".into(), id, cx))));
        navigation.child(panel_heading("도형")).child(list)
    }

    /// @brief 저장된 선형 도체의 좌표와 폭은 프로젝트 표시 단위로만 변환한다.
    pub(super) fn design_selection(&self, compact: bool, cx: &mut Context<Self>) -> Div
    {
        let key = if compact { "compact-property-selection" } else { "design-property-selection" };
        let title = self.selected.map_or_else(|| "선택한 도형 없음".to_owned(), |id| {
            self.drawing.name(id).map_or_else(|| id.to_string(), str::to_owned)
        });
        let line = self.board.conductors.iter().find(|line| self.selected == Some(line.id));
        let unit = self.length_unit;
        let (symbol, _) = crate::core_display::unit_caption(unit);
        div().flex().flex_col().gap_1().min_w_0()
            .child(panel_heading("선택 속성"))
            .child(label(key, title).px_2().py_1().text_size(px(13.)).text_color(rgb(INK))
                .when(self.selected.is_some(), |name| name.bg(rgb(0xe7effb)).font_weight(FontWeight::SEMIBOLD)))
            .when_some(line, |panel, line|
            {
                let length = |mm| crate::core_display::drawing_length(unit.from_mm(mm), 4);
                let point = |id: &'static str, title: &str, [x, y]: [f64; 2]|
                {
                    let x = length(x);
                    let y = length(y);
                    let summary = format!("{title}   X {x}   Y {y} {symbol}");
                    let visible = if compact || summary.chars().count() > 31
                    {
                        format!("{title} X   {x} {symbol}\n{title} Y   {y} {symbol}")
                    }
                    else
                    {
                        summary.clone()
                    };
                    label(id, visible).aria_value(summary).px_2().text_size(px(13.)).text_color(rgb(INK))
                };
                let value = |id: &'static str, text: String| label(id, text).px_2().text_size(px(13.)).text_color(rgb(INK));
                panel.child(point("design-start", "시작", line.start_mm))
                    .child(point("design-end", "끝", line.end_mm))
                    .child(value("design-width", format!("폭   {} {symbol}", length(line.width_mm))))
            })
            .children(self.geometry_property_button(cx).map(|button| button.text_size(px(13.))))
    }

    /// @brief 선택한 패널 순서에서도 도면을 중앙에 두고 편집기와 결과의 폭을 보존한다.
    pub(super) fn wide_board(&self, viewport: Size<Pixels>, detail: AnyElement, window: &Window, cx: &mut Context<Self>) -> Stateful<Div>
    {
        let left = (viewport.width * 0.146).clamp(px(216.), px(280.));
        let right = (viewport.width * 0.178).clamp(px(320.), px(342.));
        let height = (viewport.height - px(500.)).clamp(px(240.), px(880.));
        let inspection = self.inspection_scroll(viewport.width);
        div().id("design-layout").accessibility_id("design-layout")
            .role(Role::Group).aria_label("프로젝트와 속성을 함께 보는 설계")
            .w_full().flex().items_stretch().gap_3()
            .when(inspection.is_some(), |row| row.flex_1().min_h(px(280.)))
            .when(crate::preferences::layout(cx).design_reversed, |row| row.flex_row_reverse())
            .child(side("design-navigation", "프로젝트 탐색", left).child(self.design_navigation(cx)))
            .child(div().flex_1().self_start().min_w_0().child(self.board_panel(height, window, cx)))
            .child(side("design-inspector", "속성과 결과", right)
                .when_some(inspection, super::port_view::panel::inspector)
                .when(!self.design_is_editing() && self.port_view.is_none(), |panel| panel.child(self.design_selection(false, cx)
                    .pb_2().border_b_1().border_color(rgb(DIVIDER))))
                .child(detail))
    }
}

#[cfg(test)]
mod tests
{
    use super::{PAGE_SIZE, Uuid, entity_page};

    /// @brief 쪽을 넘기거나 마지막 도형을 숨겨도 항목이 빠지거나 중복되지 않는다.
    #[test]
    fn selected_page_follows_visible_order()
    {
        let ids = (1..=13).map(Uuid::from_u128).collect::<Vec<_>>();
        let page = |selection| entity_page(ids.iter().copied(), selection);
        let (start, rows, previous, next) = page(None);
        assert_eq!((start, rows, previous, next), (0, ids[..PAGE_SIZE].to_vec(), None, Some(ids[6])));
        let (start, rows, previous, next) = page(Some(ids[11]));
        assert_eq!((start, rows, previous, next), (6, ids[6..12].to_vec(), Some(ids[0]), Some(ids[12])));
        assert_eq!(page(next), (12, vec![ids[12]], Some(ids[6]), None));
        assert_eq!(page(Some(Uuid::nil())), page(None));
        assert_eq!(entity_page(std::iter::empty(), next), (0, vec![], None, None));
    }
}
