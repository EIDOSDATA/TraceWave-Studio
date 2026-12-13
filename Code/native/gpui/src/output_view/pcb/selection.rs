//! @brief 긴 풋프린트와 층 목록에서도 선택 식별자와 키보드 위치를 유지한다.

use super::*;

pub(super) const PAGE: usize = 8;

pub(super) struct Choices
{
    pub(super) start: usize,
    rows: [FocusTarget; PAGE],
    previous: FocusTarget,
    next: FocusTarget,
}

impl Choices
{
    /// @brief 페이지가 바뀌어도 화면에 있는 선택 항목 수만큼만 초점을 만든다.
    pub(super) fn new(first: isize, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            start: 0,
            rows: std::array::from_fn(|i| FocusTarget::new(first + i as isize, window, cx)),
            previous: FocusTarget::new(first + PAGE as isize, window, cx),
            next: FocusTarget::new(first + PAGE as isize + 1, window, cx),
        }
    }

    /// @brief 식별자와 접근성 이름은 페이지 안의 위치가 아니라 원래 행에서 읽는다.
    pub(super) fn track(&self, index: usize, button: Stateful<Div>) -> Div
    {
        self.rows[index % PAGE].track(button)
    }

    /// @brief 미사용 층뿐인 페이지에서도 반대편 이동 버튼으로 되돌아갈 수 있다.
    pub(super) fn navigation(&self, total: usize, layers: bool, cx: &mut Context<Workspace>) -> Div
    {
        let mut line = div().flex().flex_wrap().gap_1().items_center();
        for next in [false, true]
        {
            let Some(offset) = page_start(self.start, total, next) else
            {
                continue;
            };
            let (id, title, order) = match (layers, next)
            {
                (true, false) => ("pcb-layers-prev", "이전 층", 228),
                (true, true) => ("pcb-layers-next", "다음 층", 229),
                (false, false) => ("pcb-owners-prev", "이전 부품", 126),
                (false, true) => ("pcb-owners-next", "다음 부품", 127),
            };
            let button = command(control(id, title, order), cx, move |view, _, _|
            {
                let items = if layers
                {
                    rows(&view.preview["pcb_preview"]["layers"])
                }
                else
                {
                    rows(&view.context["pcb"]["footprints"])
                };
                let list = if layers { &mut view.pcb.layers } else { &mut view.pcb.owners };
                if page_start(list.start, items.len(), next) != Some(offset)
                {
                    return Ok(None);
                }
                list.start = offset;
                let first = items.iter().skip(offset).take(PAGE).position(|item|
                {
                    uuid(&item["id"]).is_some() && (!layers || item["selected"] == true)
                });
                let target = match first
                {
                    Some(index) => &list.rows[index],
                    None if next => &list.previous,
                    None => &list.next,
                };
                Ok(Some(target.handle()))
            });
            let focus = if next { &self.next } else { &self.previous };
            line = line.child(focus.track(button));
        }
        line.child(format!("{}~{}번 · 총 {total}개", self.start + 1, (self.start + PAGE).min(total)))
    }
}

/// @brief 실제 원문 행이 있는 쪽만 연다.
pub(super) fn page_start(start: usize, total: usize, next: bool) -> Option<usize>
{
    let new = if next { start.checked_add(PAGE)? } else { start.checked_sub(PAGE)? };
    (start < total && new < total).then_some(new)
}
