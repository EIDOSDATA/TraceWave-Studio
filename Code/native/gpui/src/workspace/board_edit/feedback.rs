//! @brief 끝점 조작 중에는 포인터의 반대쪽에 실제 좌표와 취소 방법을 알려 도면 영역을 유지한다.

use super::BoardEdit;
use gpui::{Div, Role, Stateful, div, prelude::*, px, rgb};
use tracewave_core::LengthDisplayUnit;

impl BoardEdit
{
    /// @brief 미확정 좌표의 스냅과 실제 전기적 연결 판정은 구별해 알린다.
    pub(in crate::workspace) fn feedback(&self, unit: LengthDisplayUnit) -> Option<Stateful<Div>>
    {
        let drag = self.drag.as_ref()?;
        let point = drag.preview.map_or_else(|| "이동할 위치를 지정하십시오.".to_owned(), |preview|
        {
            preview.description(unit)
        });
        let text = format!("{} 이동 · {point}", drag.end.label());
        let help = "도면 안에서 놓아 적용 · Esc 취소 · 전기 연결 미평가";
        let top = drag.position.y >= drag.bounds.center().y;
        Some(div().id("board-endpoint-status").accessibility_id("board-endpoint-status")
            .role(Role::Status).aria_label(format!("{text} · {help}"))
            .absolute().left_2().right_2().when(top, |row| row.top_2()).when(!top, |row| row.bottom_2())
            .text_size(px(13.)).line_height(px(18.)).text_color(rgb(0x104c95))
            .bg(rgb(0xe9f2ff)).border_1().border_color(rgb(0xa8c7ee)).rounded(px(3.)).px_2().py_1()
            .child(div().child(text)).child(div().text_size(px(12.)).text_color(rgb(0x20344c)).child(help)))
    }
}
