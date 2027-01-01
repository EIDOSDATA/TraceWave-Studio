//! @brief 탐색 행의 현재 도형에만 우클릭·메뉴 키·이름 변경과 취소 후 복귀를 연결한다.

use super::{PAGE_SIZE, Workspace};
use crate::workspace::{FocusTarget, object_name::menu};
use gpui::{Context, Div, FocusHandle, Window, div, prelude::*};
use uuid::Uuid;

/// @brief 페이지에 보이는 행의 초점만 보관하고 대상 ID는 매번 새 목록에서 읽는다.
pub(in crate::workspace) struct EntityRows
{
    handles: [FocusTarget; PAGE_SIZE],
}

impl EntityRows
{
    /// @brief 도형 행과 이름 목록이 같은 방식으로 가려진 초점을 드러낸다.
    pub(in crate::workspace) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self { handles: std::array::from_fn(|_| FocusTarget::new(30, window, cx)) }
    }
}

impl Workspace
{
    /// @brief 도형에 종속된 초점만 대상 ID를 기록한다. 도면과 확대 도구는 선택이 바뀌어도 같은 명령이다.
    pub(in crate::workspace) fn board_focus_subject(&self, focus: &FocusHandle) -> Option<Uuid>
    {
        if self.geometry_property_focus.as_ref() == Some(focus)
        {
            return self.selected;
        }
        let slot = self.entity_focus.as_ref()?.handles.iter().position(|row| &row.handle() == focus)?;
        let entities = self.drawing.visible_entities(&self.visibility);
        let (_, rows, _, _) = super::entity_page(entities, self.selected);
        rows.get(slot).copied()
    }

    /// @brief 숨긴 층은 목록에서 빼고 도형 번호는 스냅과 구속 안내에 쓰는 번호로 유지한다.
    pub(super) fn entity_row_label(&self, id: Uuid) -> String
    {
        let name = self.drawing.name(id).unwrap_or("이름 없는 도형");
        self.drawing.entity_number(id).map_or_else(|| name.to_owned(), |number| format!("{number:02}   {name}"))
    }

    /// @brief 메뉴를 열어도 도면에서 이미 선택한 도체와 검사 위치를 변경하지 않는다.
    pub(super) fn entity_rows(&self, rows: Vec<Uuid>, cx: &mut Context<Self>) -> Div
    {
        div().flex().flex_col().gap_1().min_w_0()
            .children(rows.into_iter().enumerate().map(|(index, id)|
            {
                let text = self.entity_row_label(id);
                let button = self.entity_button(format!("design-object-{id}"), text, id, cx);
                if let Some(slots) = &self.entity_focus
                {
                    menu::row(button, menu::Target::Tree(id), &slots.handles[index], cx)
                }
                else
                {
                    div().child(button)
                }
            }))
    }
}
