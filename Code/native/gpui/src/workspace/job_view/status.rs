//! @brief 선택 작업의 이름과 취소 결과를 같은 영역에 배치한다.

use super::*;

impl JobView
{
    /// @brief 선택과 실행 기록이 일치할 때만 취소 알림을 현재 작업에 붙인다.
    pub(super) fn status(&self, row: &Value) -> Div
    {
        let title = format!("선택 작업 · {}", reference::title(row));
        let heading = div().id("job-detail-kind").accessibility_id("job-detail-kind").role(Role::Heading)
            .aria_level(2).aria_label(title.clone()).text_color(rgb(0x20344c)).p_2()
            .border_l_2().border_color(rgb(0xd5deea))
            .focus(|style| style.border_color(rgb(0x1464ce)).bg(rgb(0xe7f1ff))).child(title);
        let notice = self.cancel_notice.filter(|id| self.selected == Some(*id) && identity(&row["id"]) == Some(*id));
        let header = div().min_w_0().flex().flex_wrap().items_center().justify_between().gap_1()
            .bg(rgb(0xf4f7fb)).child(self.detail_focus.track_section(heading))
            .when_some(notice, |header, id|
            {
                let message = format!("{} · 작업 {id}", state(&row["state"]));
                header.child(div().id("job-cancel-notice").accessibility_id("job-cancel-notice")
                    .role(Role::Status).aria_label(message.clone()).min_w_0().px_2().py_1()
                    .when(row["state"] == "cancel_requested", |text| text.bg(rgb(0xfff6e8)).text_color(rgb(0x865000)))
                    .child(message))
            });
        let status = state(&row["state"]);
        let phase = state(&row["phase"]);
        let line = div().flex().flex_wrap().items_center().gap_2()
            .child(label("job-detail-state", format!("상태 {status}")))
            .child(label("job-detail-phase", format!("현재 단계 {phase}")))
            .child(label("job-cancel-state", selection::cancel_state(row).to_owned())
                .when(row["state"] == "cancel_requested", |text| text.bg(rgb(0xfff6e8)).text_color(rgb(0x865000))));
        div().w_full().min_w_0().flex().flex_col().gap_2().child(header).child(line)
    }
}
