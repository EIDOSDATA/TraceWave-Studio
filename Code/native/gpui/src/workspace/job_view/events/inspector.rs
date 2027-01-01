//! @brief 로그의 선택 시점과 현재 작업 상태를 비교한 뒤 실행 원본과 개정을 대조한다.

use super::*;

/// @brief 목록을 다시 조회해도 선택한 행의 상태와 기록 시각은 원래 이벤트에서 읽는다.
fn selected_record(row: &Value) -> Div
{
    div().min_w_0().flex().flex_col().px_2().py_1().bg(rgb(0xeaf3ff))
        .child(label("job-events-selected-state", format!("선택 이벤트 상태 {}", state(&row["state"])))
            .font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(0x1157b3)))
        .child(label("job-events-selected-utc", format!("이벤트 기록 시각 {}", text(&row["utc"]))))
}

/// @brief 긴 식별자는 생략하지 않고 두 시점의 상태 아래에서 작업과 실행, 개정 순으로 읽게 한다.
fn identifiers(row: &Value, project: &Project) -> Div
{
    div().min_w_0().flex().flex_col().gap_1().border_t_1().border_color(rgb(0xd5deea)).pt_1()
        .child(label("job-events-selected", format!("작업 {} · 이벤트 {}", text(&row["job_id"]), row["seq"])))
        .child(label("job-events-run", format!("실행 {}", text(&row["run_id"]))))
        .child(label("job-events-revision", format!("실행 입력 개정 {}", text(&row["revision"]))))
        .child(label("job-events-current", format!("현재 편집 개정 {}", project.head())))
}

impl EventView
{
    /// @brief 출처를 검증하지 못하면 오류를 먼저 알리고, 검증된 상세 출처는 현재 상태 다음에 둔다.
    pub(super) fn context(
        &self, project: &Project, detail: Option<tracewave_core::Result<Value>>, source: Result<Option<Div>, String>,
        stacked: bool,
    ) -> (Option<Div>, Div)
    {
        let panel = div().min_w_0().flex().flex_col().gap_1().p_2().text_sm();
        let title = section_title("작업 문맥").text_sm();
        let Some(row) = self.selected_event() else
        {
            let empty = panel.child(title.bg(rgb(0xf4f7fb)).p_2())
                .child(label("job-events-current", format!("현재 편집 개정 {}", project.head())))
                .child(label("job-events-context-empty", "이벤트를 선택하면 입력 개정과 같은 작업의 현재 상태를 표시합니다.".to_owned()));
            return (None, empty);
        };
        let (warning, origin) = match source
        {
            Ok(origin) => (None, origin),
            Err(message) => (Some(Self::source_error("job-events", message)), None),
        };
        // 세로 배치에서만 같은 두 시점의 상태를 선택 행으로 옮긴다. 식별자는 속성에 남긴다.
        let states = div().w_full().min_w_0().flex().flex_col().gap_1()
            .children(warning)
            .child(selected_record(row))
            .when_some(detail, |panel, result| panel.child(context::event_authority(result)));
        let (inline, side) = if stacked { (Some(states), None) } else { (None, Some(states)) };
        let inspector = panel.px_1().line_height(gpui::rems(19. / 16.))
            .child(div().flex().flex_wrap().items_center().justify_between().gap_1()
                .child(title).child(format!("이벤트 {}", row["seq"])))
            .children(side)
            .child(label("job-events-relation", reference::relation(row, project.head(), project.saved_revision()).to_owned()))
            .children(origin)
            .child(identifiers(row, project));
        (inline, inspector)
    }
}
