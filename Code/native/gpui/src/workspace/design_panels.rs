//! @brief 프로젝트 탐색과 선택 속성을 하나의 2D 도면에 연결한다.

use gpui::{AnyElement, Context, Div, Pixels, Role, Size, Stateful, div, prelude::*, px, rgb};
use crate::preferences::{ShortcutCommand, current};
use uuid::Uuid;

use super::{Workspace, control_frame_base, label, section_title};

mod rows;
pub(super) use rows::EntityRows;

const PAGE_SIZE: usize = 6;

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
        .w(width).min_w_0().flex_none().flex().flex_col().gap_3().p_3()
        .border_1().border_color(rgb(0xd0d8e3)).bg(rgb(0xffffff))
}

impl Workspace
{
    /// @brief 설계 본문은 제목과 명령 다음에 오며 키보드 안내가 켜진 경우에만 한 행 아래로 밀린다.
    pub(super) fn scroll_to_design(&self, cx: &Context<Self>)
    {
        let index = 2 + usize::from(current(cx).keyboard_hints);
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
            .border_1().border_color(rgb(0xffffff)).text_sm()
            .hover(|style| style.bg(rgb(0xe9f2fa)))
            .focus(|style| style.border_color(rgb(0x125ca5)))
            .when(active, |row| row.bg(rgb(0xdceaf8)).text_color(rgb(0x0a4980)))
            .child(div().truncate().child(name))
            .on_click(cx.listener(move |view, _, _, cx| view.select_design_entity(id, cx)))
    }

    /// @brief 양쪽 패널과 좁은 창의 탐색 탭에서 같은 레이어와 도형 목록을 표시한다.
    pub(super) fn design_navigation(&self, cx: &mut Context<Self>) -> Div
    {
        let navigation = div().flex().flex_col().gap_2().min_w_0()
            .child(section_title("프로젝트"))
            .child(label("design-project-title", self.title.to_string()))
            .when(!self.design_is_editing() && self.project.head() == self.project.saved_revision(),
                |panel| {
                    panel.child(div().flex().flex_wrap().gap_1()
                        .child(self.stack_editor_button(cx))
                        .child(self.surface_editor_button(cx))
                        .child(self.scenario_editor_button(cx))
                        .child(self.installation_editor_button(cx))
                        .child(self.part_editor_button(cx))
                    )
                })
            .when(self.geometry_properties.is_none() && self.object_name.is_none()
                && (self.drawing.has_board() || !self.drawing.layers.is_empty()),
                |panel| panel.child(self.layer_panel(cx)));
        if self.design_is_editing() && self.object_name.is_none()
        {
            return navigation;
        }
        let entities = self.drawing.visible_entities(&self.visibility);
        let (start, rows, previous, next) = entity_page(entities, self.selected);
        if self.object_name.is_some()
        {
            return navigation.child(section_title("도형")).children(rows.into_iter().enumerate().map(|(index, id)| {
                let name = self.drawing.name(id).unwrap_or("이름 없는 도형");
                label(format!("design-read-only-{id}"), format!("{:02}   {name}", start + index + 1))
                    .px_2().py_1().when(self.selected == Some(id), |row| row.bg(rgb(0xdceaf8)).text_color(rgb(0x0a4980)))
            }));
        }
        let shortcut = ShortcutCommand::Rename.shortcut(current(cx).shortcuts);
        let list = div().id("design-entities").accessibility_id("design-entities")
            .role(Role::Group).aria_label("표시 중인 도형").min_w_0().flex().flex_col().gap_1()
            .when(rows.is_empty(), |panel| panel.child(label("design-entities-empty", "표시할 도형 없음".to_owned())))
            .when(!rows.is_empty() && self.project.head() == self.project.saved_revision(),
                |panel| panel.child(label("design-rename-shortcut", format!("{shortcut}  이름 바꾸기"))))
            .child(self.entity_rows(start, rows, cx))
            .child(div().flex().flex_wrap().gap_1()
                .when_some(previous, |row, id| row.child(self.entity_button(
                    "design-previous-page".into(), "이전 쪽 첫 도형".into(), id, cx)))
                .when_some(next, |row, id| row.child(self.entity_button(
                    "design-next-page".into(), "다음 쪽 첫 도형".into(), id, cx))));
        navigation.child(section_title("도형")).child(list)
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
        let symbol = unit.symbol();
        div().flex().flex_col().gap_2().min_w_0()
            .child(section_title("선택 속성"))
            .child(label(key, title))
            .when_some(line, |panel, line| {
                let point = |title: &str, [x, y]: [f64; 2]| {
                    format!("{title}   X {:.4}   Y {:.4} {symbol}", unit.from_mm(x), unit.from_mm(y))
                };
                panel.child(label("design-start", point("시작", line.start_mm)))
                    .child(label("design-end", point("끝", line.end_mm)))
                    .child(label("design-width", format!("폭   {:.4} {symbol}", unit.from_mm(line.width_mm))))
            })
            .children(self.geometry_property_button(cx))
    }

    /// @brief 넓은 창에서 도면에 남는 폭을 배정하고 편집기와 기존 결과를 오른쪽에 유지한다.
    pub(super) fn wide_board(&self, viewport: Size<Pixels>, detail: AnyElement, cx: &mut Context<Self>) -> Stateful<Div>
    {
        let left = (viewport.width * 0.146).clamp(px(216.), px(280.));
        let right = (viewport.width * 0.178).clamp(px(320.), px(342.));
        let height = (viewport.height - px(500.)).clamp(px(240.), px(880.));
        div().id("design-layout").accessibility_id("design-layout")
            .role(Role::Group).aria_label("프로젝트와 속성을 함께 보는 설계")
            .w_full().flex().items_start().gap_3()
            .child(side("design-navigation", "프로젝트 탐색", left).child(self.design_navigation(cx)))
            .child(div().flex_1().min_w_0().child(self.board_panel(height, cx)))
            .child(side("design-inspector", "속성과 결과", right)
                .when(!self.design_is_editing() && self.port_view.is_none(), |panel| panel.child(self.design_selection(false, cx)))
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
