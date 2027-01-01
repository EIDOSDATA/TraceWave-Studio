//! @brief 드릴 교환의 현재 원본과 쪽을 보존하고 전층 제조 묶음의 조건은 변경하지 않는다.

use super::*;
use selection::{PAGE, page_start};

mod layout;
mod values;

#[cfg(test)]
mod tests;

/// @brief 같은 쪽 안에서 초점 이동을 허용하고 쪽을 떠나면 기존 행과 이동 단추를 함께 만료시킨다.
#[derive(Default)]
struct Page
{
    id: Uuid,
    selected: Option<Uuid>,
}

impl Page
{
    /// @brief 목록이 길어 앞뒤로 이동해도 돌아오기 전에 만든 요청을 재사용하지 않는다.
    fn select(&mut self, page: Uuid, drills: &[Value], index: usize, source: Uuid) -> bool
    {
        if self.id != page || drills.get(index).and_then(|row| uuid(&row["id"])) != Some(source)
        {
            return false;
        }
        if position(drills, self.selected).is_some_and(|current| current / PAGE != index / PAGE)
        {
            self.id = Uuid::new_v4();
        }
        self.selected = Some(source);
        true
    }
}

pub(super) struct Selection
{
    page: Page,
    items: [FocusTarget; PAGE],
    pages: [FocusTarget; 2],
}

impl Selection
{
    /// @brief 선택한 한 쪽에 필요한 수만큼 초점을 만들고 원본 식별자로 재사용한다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            page: Page::default(),
            items: std::array::from_fn(|index| FocusTarget::new(188 + index as isize, window, cx)),
            pages: [196, 197].map(|order| FocusTarget::new(order, window, cx)),
        }
    }

    /// @brief 봉인본을 바꾼 뒤 이전 선택을 새 객체에 이월하지 않는다.
    pub(super) fn reset(&mut self)
    {
        self.page = Page::default();
    }
}

/// @brief 선택한 객체가 남아 있으면 표시 순서가 바뀌어도 같은 ID를 찾는다.
fn position(drills: &[Value], selected: Option<Uuid>) -> Option<usize>
{
    selected.and_then(|id| drills.iter().position(|item| uuid(&item["id"]) == Some(id)))
        .or_else(|| drills.iter().position(|item| uuid(&item["id"]).is_some()))
}

impl OutputView
{
    /// @brief 게시 검토와 보존 기록에서 복귀할 때 같은 가공 원본의 단추를 찾는다.
    pub(in crate::output_view::pcb) fn drill_focus(&self) -> Option<FocusHandle>
    {
        let drills = rows(&self.preview["desktop_cam"]["drills"]);
        let index = position(drills, self.pcb.drill.page.selected)?;
        Some(self.pcb.drill.items[index % PAGE].handle())
    }

    /// @brief 이전 검토에서 전달된 입력이 현재 쪽의 다른 객체를 가리키지 않게 한다.
    fn drill_action(&self, button: Stateful<Div>, index: usize, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let visit = self.visit.id();
        let page = self.pcb.drill.page.id;
        let id = uuid(&self.preview["desktop_cam"]["drills"][index]["id"]);
        let token = self.preview["review_hash"].as_str().map(str::to_owned);
        command(button, cx, move |view, _, _|
        {
            let (Some(source), Some(hash)) = (id, token.as_deref()) else
            {
                return Ok(None);
            };
            if view.mode != Mode::Pcb || view.pcb.tab != Tab::Drill || !view.detail.is_null()
                || view.visit.id() != visit || view.preview["review_hash"].as_str() != Some(hash)
            {
                return Ok(None);
            }
            let drills = rows(&view.preview["desktop_cam"]["drills"]);
            if !view.pcb.drill.page.select(page, drills, index, source)
            {
                return Ok(None);
            }
            // Tab으로 이미 초점을 둔 행도 Enter로 확정하면 상세 위치가 바뀐다.
            view.pcb.drill.items[index % PAGE].reveal_after_layout(&view.paper_area);
            Ok(view.drill_focus())
        })
    }

    /// @brief 쪽 이동은 새 첫 항목으로 초점을 옮기고 게시할 전체 드릴 집합은 그대로 둔다.
    fn drill_pages(&self, start: usize, total: usize, cx: &mut Context<Workspace>) -> Div
    {
        let mut bar = div().flex().flex_wrap().gap_2().items_center();
        for (index, (id, label)) in [("pcb-drill-prev", "이전 드릴"), ("pcb-drill-next", "다음 드릴")]
            .into_iter().enumerate()
        {
            let Some(offset) = page_start(start, total, index == 1) else
            {
                continue;
            };
            let action = self.drill_action(control(id, label, 196 + index as isize), offset, cx);
            bar = bar.child(self.pcb.drill.pages[index].track(action));
        }
        bar.child(label("pcb-drill-page", format!("{}~{}번 · 총 {total}개", start + 1, (start + PAGE).min(total))))
    }
}
