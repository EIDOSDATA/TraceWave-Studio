//! @brief 단자와 연결 검사에서 도면과 별도로 이동하는 급전 패널을 구성한다.

use super::{FocusTarget, Section, Workspace};
use crate::workspace::compact_design::stacked_width;
use gpui::{Context, Div, Pixels, ScrollHandle, Stateful, Window, prelude::*};

/// @brief 위아래로 쌓는 화면과 별도 편집 화면에는 기존 본문 이동을 유지한다.
fn separate(width: Pixels, terminals: bool, editing: bool, reviewing: bool) -> bool
{
    terminals && !stacked_width(width) && !editing && !reviewing
}

impl Workspace
{
    /// @brief 단자 검사와 관련 입력으로의 복귀가 같은 스크롤 위치를 사용하도록 한다.
    pub(in crate::workspace) fn inspection_scroll(&self, width: Pixels) -> Option<&ScrollHandle>
    {
        let ports = self.port_view.as_ref()?;
        separate(width, ports.section == Section::Terminals, ports.editing(), ports.review_open)
            .then_some(&ports.inspection)
    }
}

impl FocusTarget
{
    /// @brief 검사 결과나 위치 찾기에서 돌아갈 때 도면과 하단 도크는 이동하지 않는다.
    pub(super) fn port(order: isize, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self::in_area(order, window, cx, |view, window|
        {
            view.inspection_scroll(window.viewport_size().width).unwrap_or(&view.scroll)
        })
    }
}

/// @brief 양쪽 패널과 작은 창의 속성 탭에서 같은 본문 높이와 이동 규칙을 사용한다.
pub(in crate::workspace) fn inspector(panel: Stateful<Div>, scroll: &ScrollHandle) -> Stateful<Div>
{
    panel.min_h_0().overflow_y_scroll().track_scroll(scroll)
}

#[cfg(test)]
mod tests
{
    use super::*;
    use gpui::px;

    /// @brief 배치 경계와 초안·변경 검토에서 도면이 가려지거나 스크롤 대상이 섞이지 않아야 한다.
    #[test]
    fn only_side_by_side_terminal_reports_scroll_independently()
    {
        assert!(!separate(px(669.), true, false, false));
        for width in [670., 960., 1654.]
        {
            assert!(separate(px(width), true, false, false));
            assert!(!separate(px(width), false, false, false));
            assert!(!separate(px(width), true, true, false));
            assert!(!separate(px(width), true, false, true));
        }
    }
}
