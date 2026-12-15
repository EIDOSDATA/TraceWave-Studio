//! @brief 도면의 검토 위치를 입력 위에 유지하고 편집 안내는 좌표 아래에 표시한다.

use super::*;

impl Position
{
    /// @brief 고정 전까지 원래 좌표를 유지하고 게시 보류 상태를 같은 줄에서 알린다.
    pub(super) fn heading(&self, item: &Value, pending: bool) -> Div
    {
        let name = item["title"].as_str().unwrap_or("치수").replace(" / ", " · ");
        let mode = if item["pinned"] == true
        {
            "고정"
        }
        else
        {
            "자동"
        };
        let point = self.reviewed.as_deref().unwrap_or_default();
        let caption = format!("{name} · 검토 위치 ({point}) mm · {mode}");
        div().flex().flex_wrap().justify_between().items_center().gap_x_2()
            .child(label("output-pin-reviewed", caption))
            .when(pending, |line| line.child(label("output-pin-pending",
                "좌표 편집 중 · 게시 보류".to_owned()).text_color(rgb(0x794500))))
    }

    /// @brief 닫기 보류와 좌표 검증 결과를 함께 읽을 수 있도록 입력 뒤에 붙인다.
    pub(super) fn with_feedback(&self, editor: Div, item: &Value, cx: &App) -> Div
    {
        let editor = editor.when(self.exit_attempted, |panel| panel.child(alert("output-pin-exit",
            "입력한 좌표를 고정하거나 되돌린 뒤 다시 시도하세요.".to_owned()).text_color(rgb(0x794500))));
        match self.point(&item["pin_bounds_mm"], cx)
        {
            Ok(_) => editor.child(label("output-pin-draft",
                "미반영 · 위치를 고정하면 도면에 표시됩니다.".to_owned()).text_color(rgb(0x794500))),
            Err(error) =>
            {
                let message = match error
                {
                    Error::Schema(reason) => reason.to_string(),
                    _ => error.to_string(),
                };
                editor.child(alert("output-pin-invalid", message)
                    .text_color(rgb(0x91251e)).bg(rgb(0xffefed)).px_1())
            }
        }
    }
}
