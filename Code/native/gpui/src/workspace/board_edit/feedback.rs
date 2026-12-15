//! @brief 선·원호의 스냅과 끝점 이동 좌표를 작업 위치 반대편에 표시한다.

use super::Workspace;
use gpui::{Div, Role, Stateful, div, prelude::*, px, rgb};
use tracewave_core::LengthDisplayUnit;

impl Workspace
{
    /// @brief 표식과 같은 후보를 읽고 스냅 위치와 전기적 연결을 구분한다.
    pub(in crate::workspace) fn board_feedback(&self, unit: LengthDisplayUnit) -> Option<Stateful<Div>>
    {
        let (id, text, help, top) = if let Some(drag) = self.board_edit.drag.as_ref()
        {
            let point = drag.preview.map_or_else(|| "이동할 위치를 지정하십시오.".to_owned(), |preview|
            {
                preview.description(unit)
            });
            let text = format!("{} 이동 · {point}", drag.end.label());
            let help = "도면 안에서 놓아 적용 · Esc 취소 · 전기 연결 미평가";
            ("board-endpoint-status", text, help, drag.position.y >= drag.bounds.center().y)
        }
        else
        {
            let pick = self.geometry_draft.as_ref()?.snapped_cursor()?;
            let bounds = self.board_bounds.get()?;
            let position = self.viewport.projection(&self.drawing, bounds).apply(pick.position);
            let help = "클릭으로 점 지정 · 전기 연결 미평가";
            ("board-snap-status", pick.description(unit), help, position.y >= bounds.center().y)
        };
        Some(div().id(id).accessibility_id(id)
            .role(Role::Status).aria_label(format!("{text} · {help}"))
            .absolute().left_2().right_2().when(top, |row| row.top_2()).when(!top, |row| row.bottom_2())
            .text_size(px(13.)).line_height(px(18.)).text_color(rgb(0x104c95))
            .bg(rgb(0xe9f2ff)).border_1().border_color(rgb(0xa8c7ee)).rounded(px(3.)).px_2().py_1()
            .child(div().child(text)).child(div().text_size(px(12.)).text_color(rgb(0x20344c)).child(help)))
    }
}
