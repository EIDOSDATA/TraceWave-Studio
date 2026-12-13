//! @brief 드릴 교환의 현재 원본과 쪽을 보존하고 전층 제조 묶음의 조건은 변경하지 않는다.

use super::*;
use selection::{PAGE, page_start};

mod layout;
mod values;

#[cfg(test)]
mod tests;

pub(super) struct Selection
{
    selected: Option<Uuid>,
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
            selected: None,
            items: std::array::from_fn(|index| FocusTarget::new(188 + index as isize, window, cx)),
            pages: [196, 197].map(|order| FocusTarget::new(order, window, cx)),
        }
    }

    /// @brief 봉인본을 바꾼 뒤 이전 선택을 새 객체에 이월하지 않는다.
    pub(super) fn reset(&mut self)
    {
        self.selected = None;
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
        let index = position(drills, self.pcb.drill.selected)?;
        Some(self.pcb.drill.items[index % PAGE].handle())
    }

    /// @brief 이전 검토에서 전달된 입력이 현재 쪽의 다른 객체를 가리키지 않게 한다.
    fn drill_action(&self, button: Stateful<Div>, index: usize, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let id = uuid(&self.preview["desktop_cam"]["drills"][index]["id"]);
        let token = self.preview["review_hash"].as_str().map(str::to_owned);
        command(button, cx, move |view, _, _|
        {
            let current = uuid(&view.preview["desktop_cam"]["drills"][index]["id"]);
            if view.mode != Mode::Pcb || view.pcb.tab != Tab::Drill || !view.detail.is_null()
                || id.is_none() || current != id || token.is_none()
                || view.preview["review_hash"].as_str() != token.as_deref()
            {
                return Ok(None);
            }
            view.pcb.drill.selected = id;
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
