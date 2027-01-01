//! @brief 검색 목록 이동과 긴 보고서의 키보드 탐색을 지원한다.

/// @brief 빈 검색에는 선택을 만들지 않고 처음과 끝에서 목록 밖으로 벗어나지 않는다.
pub(crate) fn next_index(index: usize, count: usize, key: &str) -> Option<usize>
{
    let last = count.checked_sub(1)?;
    match key
    {
        "up" => Some(index.saturating_sub(1)),
        "down" => Some(index.saturating_add(1).min(last)),
        "home" => Some(0),
        "end" => Some(last),
        _ => None,
    }
}

/// @brief 문헌 상세와 복구 보고서에서 초점을 유지하며 위아래가 겹치도록 한 쪽씩 이동한다.
pub(crate) fn scroll_detail(scroll: &gpui::ScrollHandle, key: &str) -> bool
{
    let mut offset = scroll.offset();
    let step = scroll.bounds().size.height * 0.85;
    let Some(y) = page_offset(offset.y, step, scroll.max_offset().y, key) else
    {
        return false;
    };
    offset.y = y;
    scroll.set_offset(offset);
    true
}

/// @brief 창을 키워 이전 위치가 새 본문을 벗어날 때도 양쪽 끝을 넘지 않는다.
fn page_offset(y: gpui::Pixels, step: gpui::Pixels, limit: gpui::Pixels, key: &str) -> Option<gpui::Pixels>
{
    use gpui::px;
    let end = -limit.max(px(0.));
    let next = match key
    {
        "pageup" => y + step,
        "pagedown" => y - step,
        "home" => px(0.),
        "end" => end,
        _ => return None,
    };
    Some(next.clamp(end, px(0.)))
}

#[cfg(test)]
mod tests
{
    use super::*;
    use gpui::px;

    /// @brief 긴 출처에서 첫 줄과 마지막 줄로 복귀하고 다른 키는 가로채지 않는다.
    #[test]
    fn document_navigation_keeps_other_keys()
    {
        let at = |key| page_offset(px(-96.), px(85.), px(220.), key);
        assert_eq!(at("home"), Some(px(0.)));
        assert_eq!(at("end"), Some(px(-220.)));
        assert_eq!(at("pageup"), Some(px(-11.)));
        assert_eq!(at("pagedown"), Some(px(-181.)));
        for key in ["tab", "escape", "up", "enter"]
        {
            assert_eq!(at(key), None);
        }
    }

    /// @brief 확대와 카드 교체로 본문이 짧아진 경우 이전 카드의 여백으로 가지 않는다.
    #[test]
    fn shorter_document_clamps_both_edges()
    {
        assert_eq!(page_offset(px(-185.), px(90.), px(32.), "pageup"), Some(px(-32.)));
        assert_eq!(page_offset(px(-45.), px(90.), px(60.), "pageup"), Some(px(0.)));
        assert_eq!(page_offset(px(-45.), px(90.), px(60.), "pagedown"), Some(px(-60.)));
        assert_eq!(page_offset(px(-45.), px(90.), px(0.), "end"), Some(px(0.)));
    }
}
