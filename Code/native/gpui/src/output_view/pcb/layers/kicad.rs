//! @brief KiCad로 내보낼 층의 범위와 한 번에 표시하는 층을 구분한다.

use super::{Div, FocusTarget, Stateful, div, label};
use gpui::{Role, prelude::*, rgb};

/// @brief 원본 이름 열은 층 선택 단추의 좌우 여백을 포함해 넓게 둔다.
pub(super) const COLUMNS: [u16; 4] = [7, 4, 3, 4];

/// @brief 사용 미정인 마지막 층도 읽을 수 있도록 선택 단추와 별도로 출력 범위를 안내한다.
fn scope(footprint: bool) -> (&'static str, &'static str)
{
    if footprint
    {
        ("pcb-footprint-scope", "선택한 부품의 형상만 출력합니다. 원래 배치와 넷은 sidecar.json에 보존합니다.")
    }
    else
    {
        ("pcb-kicad-outline", "기판 외곽 · Edge.Cuts · 게시 후 닫힌 외곽 확인")
    }
}

/// @brief 현재 표시 층, 원본 대응표, 실제 출력 범위를 한꺼번에 드러낸다.
/// @details 전체 높이가 본문을 넘으면 첫 자식인 미리보기부터 표시한다.
pub(super) fn layout(
    picture: Option<Stateful<Div>>, mapping: Div, active: &str, count: String,
    footprint: bool, focus: &FocusTarget, scope_focus: &FocusTarget,
) -> Div
{
    let status = div().flex().flex_wrap().items_center().justify_between().gap_x_2().gap_y_1()
        .child(label("pcb-display-layer", format!("표시 층 {active} · 방향키 전환")))
        .child(div().flex().flex_wrap().gap_x_2()
            .child(label("pcb-layer-heading", "원본 층".to_owned()).font_weight(gpui::FontWeight::SEMIBOLD))
            .child(label("pcb-layer-count", count)));
    let (id, text) = scope(footprint);
    let notice = div().id(id).accessibility_id(id).role(Role::Group).aria_label(text)
        .track_focus(&scope_focus.handle()).min_w_0().text_sm().text_color(rgb(0x425970))
        .border_l_2().border_color(rgb(0xd5deea)).pl_1()
        .focus(|style| style.bg(rgb(0xe7f1ff)).border_color(rgb(0x1464ce)))
        .child(text);
    let details = scope_focus.track_trailing_preview(div().w_full().min_w_0().flex().flex_col().gap_1()
        .child(mapping).child(notice));
    let panel = div().w_full().min_w_0().flex().flex_col().gap_1()
        .children(picture)
        .child(status)
        .child(details);
    focus.track_input(panel)
}

#[cfg(test)]
mod tests
{
    /// @brief 단독 부품의 출력 범위에서 기판 외곽 검수와 넷 포함을 약속하지 않는다.
    #[test]
    fn keyboard_scope_identifies_the_board_or_only_the_selected_footprint()
    {
        let (board, outline) = super::scope(false);
        let (part, saved) = super::scope(true);
        assert_eq!(board, "pcb-kicad-outline");
        assert_eq!(part, "pcb-footprint-scope");
        assert!(outline.contains("Edge.Cuts"));
        assert!(!saved.contains("Edge.Cuts"));
        assert!(saved.contains("배치와 넷은 sidecar.json에 보존"));
    }
}
